#include <QApplication>
#include <QSystemTrayIcon>
#include <QDir>
#include <QFileInfo>
#include <QDateTime>
#include <QShortcut>
#include <QTimer>
#include <QIcon>
#include <QEvent>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStringList>
#include <atomic>
#include <csignal>
#include <cstdio>
#include "OverlayWindow.h"
#include "RecordingBorderWindow.h"
#include "RecordingManager.h"
#include "HistoryWindow.h"
#include "PreferencesWindow.h"
#include "TrayIcon.h"
#include "RecordingController.h"
#include "ClickTap.h"
#include "Logger.h"
#include "Shortcuts.h"
#include "SnapforgeClient.h"
#ifdef Q_OS_MACOS
#include "WorkspaceSleepObserver.h"
#include "SpaceChangeObserver.h"
#endif

// Preferences window — used by the mac hotkey handler below AND by the
// save/copy paths, so it lives outside the Q_OS_MACOS block.
static PreferencesWindow *g_prefsRef = nullptr;

#ifdef Q_OS_MACOS
#include <Carbon/Carbon.h>
#include <objc/runtime.h>
#include <objc/message.h>
#include <array>

// macOS global hotkey callback
static OverlayWindow     *g_overlay   = nullptr;
static RecordingManager  *g_recording = nullptr;
static HistoryWindow     *g_history   = nullptr;

// Hotkey IDs
static const UInt32 kHotkeyIDScreenshot  = 1;
static const UInt32 kHotkeyIDRecord      = 2;
static const UInt32 kHotkeyIDHistory     = 3;
static const UInt32 kHotkeyIDFullscreen  = 4;
static const UInt32 kHotkeyIDPreferences = 5;

// H6: track every registered hotkey so we can unregister them on quit.
// Previously we only kept the last one, so two were leaked on app exit.
static std::array<EventHotKeyRef, 5> g_hotkeys = { nullptr, nullptr, nullptr, nullptr, nullptr };

// Installed Carbon handler. Kept so a wake can remove/reinstall it: macOS can
// drop the application event handler across sleep, leaving hotkeys dead even
// though RegisterEventHotKey still reports success.
static EventHandlerRef g_hotkeyHandler = nullptr;

// True while Preferences is recording a new chord; the global chords are
// deliberately released then, so a wake must not steal them back mid-capture.
static bool g_hotkeyCaptureActive = false;

static const OSType kHotkeySignature = 'SNPF';

OSStatus hotkeyHandler(EventHandlerCallRef, EventRef event, void *) {
    EventHotKeyID firedID{};
    const OSStatus paramStatus = GetEventParameter(event, kEventParamDirectObject,
                                                   typeEventHotKeyID, nullptr,
                                                   sizeof(firedID), nullptr, &firedID);
    if (paramStatus != noErr) {
        qWarning("hotkey: GetEventParameter failed (status=%d)", static_cast<int>(paramStatus));
        return eventNotHandledErr;
    }
    // Only dispatch our own registrations; anything else (another component
    // in-process registering hotkeys) is passed on untouched.
    if (firedID.signature != kHotkeySignature) {
        return eventNotHandledErr;
    }

    // Fix #14: ignore any hotkey that would re-enter the overlay while it's
    // already doing real work (drawing, region committed, annotating, or
    // mid-capture). Visible-but-idle is treated as recoverable: AppKit can
    // hide an NSPanel out from under Qt on deactivation, leaving isVisible()
    // desynced. isBusy() consults real state instead of bare visibility.
    const bool overlayBusy = g_overlay && g_overlay->isBusy();
    qDebug("hotkey id=%u overlayExists=%d overlayVisible=%d overlayBusy=%d overlayMinimized=%d",
           (unsigned)firedID.id,
           g_overlay != nullptr,
           g_overlay && g_overlay->isVisible(),
           overlayBusy,
           g_overlay && g_overlay->isMinimized());

    // Idle-hide: if overlay is visible but not busy, force a clean reset
    // before re-activating so we don't stack a fresh activate() on top of a
    // stale shown-but-desynced window.
    auto resetIfStale = []() {
        if (g_overlay && g_overlay->isVisible()) g_overlay->hide();
    };

    auto notifyBusy = []() {
        // Give the user some feedback so the hotkey doesn't feel dead. The
        // record-toggle path intentionally bypasses this — stopping an
        // in-progress recording is the whole point.
        QApplication::beep();
        auto *tray = qobject_cast<QSystemTrayIcon *>(
            qApp->property("systemTray").value<QObject *>());
        if (tray) {
            tray->showMessage("Snapforge",
                              "Capture in progress",
                              QSystemTrayIcon::Information, 2000);
        }
    };

    switch (firedID.id) {
    case kHotkeyIDScreenshot:
        if (g_overlay) {
            if (overlayBusy) notifyBusy();
            else {
                resetIfStale();
                QTimer::singleShot(0, g_overlay, &OverlayWindow::activate);
            }
        }
        break;

    case kHotkeyIDFullscreen:
        if (g_overlay) {
            if (overlayBusy) notifyBusy();
            else {
                resetIfStale();
                QTimer::singleShot(0, g_overlay, &OverlayWindow::activateFullscreen);
            }
        }
        break;

    case kHotkeyIDRecord:
        if (g_recording && g_overlay) {
            if (g_recording->isRecording()) {
                QTimer::singleShot(0, g_recording, &RecordingManager::stopRecording);
            } else if (g_recording->isBusy()) {
                // Still finalizing the previous recording: don't open the
                // region picker for a start that would be rejected anyway.
                QApplication::beep();
                auto *tray = qobject_cast<QSystemTrayIcon *>(
                    qApp->property("systemTray").value<QObject *>());
                if (tray) {
                    tray->showMessage("Snapforge", "Still finalizing the previous recording",
                                      QSystemTrayIcon::Information, 2000);
                }
            } else if (overlayBusy) {
                notifyBusy();
            } else {
                resetIfStale();
                QTimer::singleShot(0, g_overlay, &OverlayWindow::activateForRecording);
            }
        }
        break;

    case kHotkeyIDHistory:
        if (g_history) {
            if (overlayBusy) {
                notifyBusy();
            } else {
                // Context object + re-check: g_history is nulled at
                // aboutToQuit, so a quit racing the queued dispatch must not
                // deref it (matches the screenshot/record paths above).
                QTimer::singleShot(0, g_history, []() {
                    if (!g_history) return;
                    g_history->refreshHistory();
                    g_history->show();
                    g_history->raise();
                    g_history->activateWindow();
                });
            }
        }
        break;

    case kHotkeyIDPreferences:
        if (g_prefsRef) {
            if (overlayBusy) {
                notifyBusy();
            } else {
                // Context object + re-check, same as the history path:
                // g_prefsRef is nulled at aboutToQuit, so a quit racing the
                // queued dispatch must not deref it.
                QTimer::singleShot(0, g_prefsRef, []() {
                    if (!g_prefsRef) return;
                    g_prefsRef->show();
                    g_prefsRef->raise();
                    g_prefsRef->activateWindow();
                });
            }
        }
        break;

    default:
        break;
    }

    return noErr;
}

// Wrap RegisterEventHotKey so a failed registration (e.g. another app already
// owns the chord) is logged and reported instead of silently swallowed. `name`
// is shown so the user can correlate the warning with the action that won't
// fire. Returns false on failure.
static bool registerHotkeyChecked(unsigned int virtualKey,
                                  unsigned int modifiers,
                                  EventHotKeyID hotKeyID,
                                  EventHotKeyRef *outRef,
                                  const char *name) {
    OSStatus status = RegisterEventHotKey(virtualKey, modifiers, hotKeyID,
                                          GetApplicationEventTarget(), 0, outRef);
    if (status != noErr || *outRef == nullptr) {
        qWarning("RegisterEventHotKey failed for %s (status=%d) — chord may be in use by another app",
                 name, static_cast<int>(status));
        *outRef = nullptr;
        return false;
    }
    return true;
}

static UInt32 hotkeyIdFor(const QString &actionKey) {
    if (actionKey == QLatin1String("screenshot")) return kHotkeyIDScreenshot;
    if (actionKey == QLatin1String("record"))     return kHotkeyIDRecord;
    if (actionKey == QLatin1String("history"))     return kHotkeyIDHistory;
    if (actionKey == QLatin1String("fullscreen"))  return kHotkeyIDFullscreen;
    if (actionKey == QLatin1String("preferences")) return kHotkeyIDPreferences;
    return 0;
}

// Register every global chord from the shared config (one Snapshot), parsed
// into Carbon vk+mods. g_hotkeys[i] mirrors shortcuts::kGlobalActions[i] so
// unregisterGlobalHotkeys can release them all. An invalid or in-use chord is
// logged and left null — the rest still register. Returns a human-readable
// entry ("⌘⇧S (screenshot)") per chord that did NOT register, for the tray.
static QStringList registerAllChords() {
    EventHotKeyID hotKeyID;
    hotKeyID.signature = kHotkeySignature;
    QStringList failed;
    const shortcuts::Snapshot cfg;

    int i = 0;
    for (const auto &action : shortcuts::kGlobalActions) {
        const QString key = QString::fromLatin1(action.actionKey);
        const QString chord = cfg.chord(key);
        const QString label = QStringLiteral("%1 (%2)").arg(shortcuts::glyphs(chord), key);
        uint32_t vk = 0, mods = 0;
        hotKeyID.id = hotkeyIdFor(key);
        g_hotkeys[i] = nullptr;
        if (chord.isEmpty()) {
            // Not bound: nothing to register, and not a failure.
        } else if (shortcuts::isValidGlobalChord(chord) && shortcuts::toCarbon(chord, &vk, &mods)) {
            const QByteArray name = QStringLiteral("%1 (%2)").arg(chord, key).toUtf8();
            if (!registerHotkeyChecked(vk, mods, hotKeyID, &g_hotkeys[i], name.constData()))
                failed << label;
        } else {
            qWarning("Hotkey '%s' has invalid chord \"%s\" (needs Cmd/Ctrl/Alt + a known key) — not registered",
                     action.actionKey, qPrintable(chord));
            failed << label;
        }
        ++i;
    }
    return failed;
}

// One tray banner listing every chord that didn't register, so a dead hotkey
// isn't only visible in the log.
static void reportHotkeyFailures(const QStringList &failed) {
    if (failed.isEmpty()) return;
    auto *tray = qobject_cast<QSystemTrayIcon *>(
        qApp->property("systemTray").value<QObject *>());
    if (tray) {
        tray->showMessage("Snapforge — Hotkeys unavailable",
                          "Could not register: " + failed.join(", ")
                              + ". Another app may be using them; change them in Preferences.",
                          QSystemTrayIcon::Warning, 6000);
    }
}

// Remove every registered chord. The dispatch handler stays installed (it's
// cheap and reused); used when Preferences records a chord and on reload.
void unregisterGlobalHotkeys() {
    for (auto &ref : g_hotkeys) {
        if (ref) {
            UnregisterEventHotKey(ref);
            ref = nullptr;
        }
    }
}

// (Re)install the Carbon dispatch handler and bind every configured chord.
// Always removes a previous handler first: after sleep macOS can silently
// drop it, and reinstalling is the only way to make hotkeys dispatch again.
// Returns a list of chords that failed to register (empty = all good).
static QStringList installAndRegisterGlobalHotkeys() {
    if (g_hotkeyHandler) {
        RemoveEventHandler(g_hotkeyHandler);
        g_hotkeyHandler = nullptr;
    }

    EventTypeSpec eventType;
    eventType.eventClass = kEventClassKeyboard;
    eventType.eventKind  = kEventHotKeyPressed;

    const OSStatus st = InstallApplicationEventHandler(&hotkeyHandler, 1, &eventType,
                                                       nullptr, &g_hotkeyHandler);
    if (st != noErr || !g_hotkeyHandler) {
        qCritical("InstallApplicationEventHandler failed (status=%d) — global hotkeys disabled",
                  static_cast<int>(st));
        return { QStringLiteral("global hotkey handler") };
    }

    return registerAllChords();
}

void registerGlobalHotkey() {
    QStringList failed = installAndRegisterGlobalHotkeys();
    if (failed.removeAll(QStringLiteral("global hotkey handler")) > 0) {
        auto *tray = qobject_cast<QSystemTrayIcon *>(
            qApp->property("systemTray").value<QObject *>());
        if (tray) {
            tray->showMessage("Snapforge — Hotkeys unavailable",
                              "Global hotkeys could not be installed; use the menu bar icon.",
                              QSystemTrayIcon::Warning, 6000);
        }
    }
    reportHotkeyFailures(failed);
}

// Re-arm global hotkeys after sleep / a user-session switch. The OS can drop
// both the Carbon EventHandlerRef and the registrations while the process is
// suspended; the app keeps running, but every shortcut silently dies until
// restart. Reinstalling + rebinding fixes that. The WindowServer/SCK daemons
// can still be settling right after wake, so a failed attempt gets one
// delayed retry before we surface it to the user.
void reregisterGlobalHotkeys() {
    if (g_hotkeyCaptureActive) {
        qInfo("System wake: hotkey re-registration skipped (Preferences is recording a chord)");
        return;
    }

    unregisterGlobalHotkeys();
    QStringList failed = installAndRegisterGlobalHotkeys();
    if (failed.isEmpty()) {
        qInfo("System wake: global hotkeys re-registered");
        return;
    }

    qWarning("System wake: hotkey registration incomplete (%s) — retrying in 750 ms",
             qPrintable(failed.join(QStringLiteral(", "))));
    QTimer::singleShot(750, qApp, []() {
        if (g_hotkeyCaptureActive) return;
        unregisterGlobalHotkeys();
        const QStringList second = installAndRegisterGlobalHotkeys();
        reportHotkeyFailures(second);
        if (second.isEmpty())
            qInfo("System wake: global hotkeys re-registered on retry");
        else
            qWarning("System wake: hotkey re-registration failed after retry");
    });
}

// Re-read chords from config and rebind. Called after Preferences saves new
// hotkeys so the live global shortcuts follow without an app restart. The
// dispatch handler installed in registerGlobalHotkey stays put.
void reloadGlobalHotkeys() {
    unregisterGlobalHotkeys();
    reportHotkeyFailures(registerAllChords());
}
#endif

// Bridge Rust `tracing` records into the Qt Logger so Rust diagnostics land in
// the same rotating log file as the C++ side. Registered with
// snapforge_set_log_callback at startup. Fires from arbitrary Rust threads;
// Logger::log is mutex-guarded so this is safe to call off the main thread.
// Must not throw — keep it noexcept and trivial.
// snapforge_set_log_callback ignores NULL, so the callback can't be
// unregistered; this flag turns it into a stderr fallback once main() is
// returning and the Logger singleton is about to be destroyed.
static std::atomic<bool> g_rustLogToLogger{true};

static void rustLogCallback(int level, const char *msg) noexcept {
    if (!msg) return;
    if (!g_rustLogToLogger.load(std::memory_order_acquire)) {
        fprintf(stderr, "%s\n", msg);
        return;
    }
    QtMsgType qtLevel;
    switch (level) {
        case sf::LogTrace:
        case sf::LogDebug: qtLevel = QtDebugMsg;    break;
        case sf::LogInfo:  qtLevel = QtInfoMsg;     break;
        case sf::LogWarn:  qtLevel = QtWarningMsg;  break;
        case sf::LogError: qtLevel = QtCriticalMsg; break;
        default:           qtLevel = QtInfoMsg;     break;
    }
    Logger::instance()->log(qtLevel, QStringLiteral("rust"),
                            QString::fromUtf8(msg));
}

// Screenshot format index (0/1/2) → file extension. Shared by buildFilename
// and saveImage so the two can't drift.
static const char *kFormatExt[] = { "png", "jpg", "webp" };

static QString buildFilename(const QString &pattern, int fmt) {
    QString timestamp = QDateTime::currentDateTime().toString("yyyy-MM-dd_HH-mm-ss");
    QString ext = kFormatExt[qBound(0, fmt, 2)];

    if (pattern.isEmpty()) {
        return QStringLiteral("screenshot_%1.%2").arg(timestamp, ext);
    }

    // Replace {date}, {time}, {datetime} tokens
    QString name = pattern;
    name.replace("{date}", QDateTime::currentDateTime().toString("yyyy-MM-dd"));
    name.replace("{time}", QDateTime::currentDateTime().toString("HH-mm-ss"));
    name.replace("{datetime}", timestamp);

    // Ensure correct extension
    if (!name.endsWith("." + ext)) {
        // Remove any existing extension from pattern
        int dot = name.lastIndexOf('.');
        if (dot > 0) name.truncate(dot);
        name += "." + ext;
    }
    return name;
}

static void saveImage(const QImage &img) {
    if (img.isNull()) return;
    QImage rgba = img.convertToFormat(QImage::Format_RGBA8888);

    // Read preferences
    int fmt = g_prefsRef ? g_prefsRef->screenshotFormat() : 0;
    int quality = g_prefsRef ? g_prefsRef->jpgQuality() : 90;
    QString pattern = g_prefsRef ? g_prefsRef->filenamePattern() : QString();

    // Save directory
    QString dir;
    if (g_prefsRef && !g_prefsRef->saveDirectory().isEmpty()) {
        dir = g_prefsRef->saveDirectory();
    } else {
        const QString saveDir = sf::defaultSavePath();
        dir = !saveDir.isEmpty() ? saveDir : QDir::homePath() + "/Pictures/Snapforge";
    }

    // Fix #16: if the directory doesn't exist, try to create it. We skip the
    // QFileInfo::isWritable pre-check — it's unreliable on macOS under
    // sandboxing / TCC and can return false for paths that are in fact
    // writable. Let snapforge_save_prerendered attempt the write and surface
    // the real errno via the tray if it fails.
    QDir d(dir);
    if (!d.exists()) {
        if (!QDir().mkpath(dir)) {
            auto *tray = qobject_cast<QSystemTrayIcon *>(
                qApp->property("systemTray").value<QObject *>());
            if (tray) {
                tray->showMessage("Snapforge — Save failed",
                                  "Could not create save directory: " + dir,
                                  QSystemTrayIcon::Warning, 5000);
            }
            qWarning("Save failed: cannot create %s", qPrintable(dir));
            return;
        }
    }
    QString filename = buildFilename(pattern, fmt);
    QString path = dir + "/" + filename;

    // Use-case FFI: snapforge_save_prerendered handles encode+write,
    // (optional) clipboard, and (optional) history indexing in one call.
    // We pass the Qt-composited RGBA bytes verbatim — same input the
    // deprecated snapforge_save_image used to take.
    sf::SaveReq req;
    req.outputPath = path;
    req.format = QString::fromLatin1(kFormatExt[qBound(0, fmt, 2)]);
    req.quality = quality;
    req.copyToClipboard = false; // copyImage handles that separately
    req.addToHistory = true;

    const std::optional<QString> saved =
        sf::savePrerendered(rgba.constBits(),
                            static_cast<size_t>(rgba.sizeInBytes()),
                            rgba.width(), rgba.height(), req);
    if (saved) {
        // The core may uniquify the name (foo-1.png) to avoid overwriting an
        // existing file; report the path it actually wrote.
        const QString savedPath = saved->isEmpty() ? path : *saved;
        qDebug("Saved: %s", qPrintable(savedPath));

        // Show notification if enabled
        if (g_prefsRef && g_prefsRef->showNotifEnabled()) {
            auto *tray = qobject_cast<QSystemTrayIcon *>(
                qApp->property("systemTray").value<QObject *>());
            if (tray) {
                tray->showMessage("Snapforge", "Screenshot saved: " + QFileInfo(savedPath).fileName(),
                                  QSystemTrayIcon::Information, 2000);
            }
        }
    } else {
        const QString errDetail = sf::lastError();
        auto *tray = qobject_cast<QSystemTrayIcon *>(
            qApp->property("systemTray").value<QObject *>());
        if (tray) {
            tray->showMessage("Snapforge — Save failed",
                              "Could not write " + filename + " (disk full or permission denied?)",
                              QSystemTrayIcon::Warning, 5000);
        }
        qWarning("Save failed: savePrerendered failed for %s: %s",
                 qPrintable(path), qPrintable(errDetail));
    }
}

static void copyImage(const QImage &img) {
    if (img.isNull()) return;
    QImage rgba = img.convertToFormat(QImage::Format_RGBA8888);

    // Clipboard-only: leave outputPath empty so the use case skips encode +
    // write + history and only touches NSPasteboard.
    sf::SaveReq req;
    req.copyToClipboard = true;
    const std::optional<QString> res =
        sf::savePrerendered(rgba.constBits(),
                            static_cast<size_t>(rgba.sizeInBytes()),
                            rgba.width(), rgba.height(), req);
    if (res) {
        qDebug("Copied to clipboard");
    } else {
        const QString err = sf::lastError();
        if (!err.isEmpty())
            qWarning("Clipboard copy failed: %s", qUtf8Printable(err));
        else
            qWarning("Clipboard copy failed");
    }
}

int main(int argc, char *argv[]) {
    // A write to the ffmpeg pipe after ffmpeg died must surface as EPIPE, not
    // kill the whole app. The encoder also guards this; belt-and-braces.
    signal(SIGPIPE, SIG_IGN);

    // CRITICAL: Suppress Qt's internal [NSApp activateIgnoringOtherApps:YES]
    // in QCocoaWindow::raise(). Without this, raise() triggers a Space switch.
    qputenv("QT_MAC_SET_RAISE_PROCESS", "0");

    // Route qDebug/qWarning/qInfo/qCritical to the on-disk log + ring buffer
    // before any other init so startup messages get captured.
    Logger::install();

    // Route Rust `tracing` diagnostics into the same log file. Done right after
    // Logger::install so any Rust call below (permission check, etc.) is logged.
    sf::setLogCallback(rustLogCallback);

    // Declared before every other local so it is destroyed LAST, after all the
    // stack objects below (whose destructors may still log into the file).
    // It then stops routing logs into the Logger singleton before that
    // function-local static is destroyed after main returns: later Qt messages
    // go to Qt's default stderr handler, late Rust records to stderr (the FFI
    // ignores a NULL callback, so we gate ours instead of unregistering it).
    struct LogShutdownGuard {
        ~LogShutdownGuard() {
            g_rustLogToLogger.store(false, std::memory_order_release);
            qInstallMessageHandler(nullptr);
            Logger::instance()->shutdown();
        }
    } logShutdownGuard;

    QApplication app(argc, argv);
    app.setApplicationName("Snapforge");
#ifdef SNAPFORGE_VERSION
    app.setApplicationVersion(QStringLiteral(SNAPFORGE_VERSION));
#endif
    Logger::instance()->logBanner();
    app.setQuitOnLastWindowClosed(false);

    // App-wide icon used by Dock, task switcher, and any generic windows.
    // Tray uses its own smaller variant further down.
    {
        QIcon appIcon;
        appIcon.addFile(":/icons/app-512.png", QSize(512, 512));
        appIcon.addFile(":/icons/tray@2x.png", QSize(256, 256));
        appIcon.addFile(":/icons/tray.png", QSize(128, 128));
        if (!appIcon.isNull()) {
            QApplication::setWindowIcon(appIcon);
        }
    }

#ifdef Q_OS_MACOS
    // Set activation policy to Accessory — this is the KEY to preventing
    // Space switches. An accessory app can show windows over fullscreen
    // apps without macOS pulling the user to another Space.
    // This is equivalent to Electron's app.dock.hide() which is how
    // CleanShot X, Shottr, and similar tools work.
    {
        id nsApp = (id)objc_getClass("NSApplication");
        id sharedApp = ((id (*)(id, SEL))objc_msgSend)(nsApp, sel_registerName("sharedApplication"));
        // NSApplicationActivationPolicyAccessory = 1
        ((void (*)(id, SEL, long))objc_msgSend)(sharedApp, sel_registerName("setActivationPolicy:"), 1);
    }
#endif

    // Request permission if needed
    if (!sf::hasPermission()) {
        sf::requestPermission();
    }

    // Pre-create overlay and warm up the window server registration
    // Use zero-opacity show to avoid visible flash
    OverlayWindow overlay;
    g_overlay = &overlay;
    // No pre-warm needed — opaque overlay with screenshot background
    // eliminates visible window transition

    // Handle screenshot save (+ auto-copy if enabled)
    QObject::connect(&overlay, &OverlayWindow::screenshotReady,
                     [](QImage composited, int /*w*/, int /*h*/) {
        saveImage(composited);
        if (g_prefsRef && g_prefsRef->autoCopyEnabled()) {
            copyImage(composited);
        }
    });

    // Handle clipboard copy
    QObject::connect(&overlay, &OverlayWindow::clipboardReady,
                     [](QImage composited, int /*w*/, int /*h*/) {
        copyImage(composited);
    });

    // Create manager/window instances
    RecordingManager recording;
    // Persistent outline around a region recording. Prepared when the overlay
    // commits a region, shown only once the recording actually starts, and
    // excluded from the capture itself (NSWindowSharingNone).
    RecordingBorderWindow recordingBorder;

#ifdef Q_OS_MACOS
    // Fix #10: auto-pause/resume around system sleep.
    WorkspaceSleepObserver sleepObserver(&recording);
    Q_UNUSED(sleepObserver);
    // Re-activate overlay when user returns from another Space / fullscreen
    // app — otherwise key-window state is lost and shortcuts go dead.
    SpaceChangeObserver spaceObserver(&overlay);
    Q_UNUSED(spaceObserver);
#endif

    // Connect recording requested from overlay
    QObject::connect(&overlay, &OverlayWindow::recordingRequested,
                     [&](int display, QRect region, QRect globalRegion) {
        // Prepare the outline now; show it from recordingStarted so a failed
        // start never leaves a border on screen.
        recordingBorder.setRegion(globalRegion);
        const QString saveDir = sf::defaultSavePath();
        QString dir = !saveDir.isEmpty() ? saveDir : QDir::homePath() + "/Movies/Snapforge";
        recording.startRecording(display, region, dir);
    });
    g_recording = &recording;

    // Keep the border in sync with the recording lifecycle.
    QObject::connect(&recording, &RecordingManager::recordingStarted,
                     &recordingBorder, &RecordingBorderWindow::showForPreparedRegion);
    QObject::connect(&recording, &RecordingManager::recordingFinalizing,
                     &recordingBorder, &RecordingBorderWindow::clear);
    QObject::connect(&recording, &RecordingManager::recordingStopped,
                     &recordingBorder, [&recordingBorder](const QString &) {
        recordingBorder.clear();
    });
    QObject::connect(&recording, &RecordingManager::recordingError,
                     &recordingBorder, [&recordingBorder](const QString &) {
        recordingBorder.clear();
    });
    QObject::connect(&recording, &RecordingManager::recordingPaused,
                     &recordingBorder, [&recordingBorder]() {
        recordingBorder.setPaused(true);
    });
    QObject::connect(&recording, &RecordingManager::recordingResumed,
                     &recordingBorder, [&recordingBorder]() {
        recordingBorder.setPaused(false);
    });

    HistoryWindow history;
    g_history = &history;

    PreferencesWindow prefs;
    g_prefsRef = &prefs;

    // Fix #20: re-apply theme whenever the system palette changes. The
    // filter fires for any QApplication palette change (which QPA triggers
    // on macOS dark mode flips). "Auto" follows; explicit Light/Dark ignore.
    class PaletteFilter : public QObject {
    public:
        PreferencesWindow *prefs;
        explicit PaletteFilter(PreferencesWindow *p, QObject *parent)
            : QObject(parent), prefs(p) {}
        bool eventFilter(QObject *obj, QEvent *event) override {
            if (event->type() == QEvent::ApplicationPaletteChange && prefs) {
                prefs->applyTheme();
            }
            return QObject::eventFilter(obj, event);
        }
    };
    auto *paletteFilter = new PaletteFilter(&prefs, &app);
    app.installEventFilter(paletteFilter);

    // Global mouse-down tap. Only started while recording AND the pref is on,
    // purely to probe the permission grant — a failure surfaces as a tray
    // banner while the recording continues. Click ripples themselves are baked
    // into the video by the Rust encoder. ClickTap wraps the snapforge_clicks_*
    // use-case FFI, so this works on every platform Snapforge ships.
    ClickTap clickTap;

    // Sync prefs → overlay
    auto syncPrefsToOverlay = [&]() {
        overlay.setRememberRegion(prefs.rememberRegionEnabled());
        // Restore the remembered region persisted from a previous run.
        overlay.setLastRegion(prefs.lastRegion());
        // Overlay-local shortcuts (tools/sizes/actions) follow a prefs save
        // just like the global Carbon chords do.
        overlay.reloadKeyBindings();
    };
    QObject::connect(&prefs, &PreferencesWindow::configSaved, syncPrefsToOverlay);
    // Persist the region whenever a capture commits with "remember region" on.
    QObject::connect(&overlay, &OverlayWindow::lastRegionChanged,
                     &prefs, &PreferencesWindow::setLastRegion);
    // M13: when prefs change, re-read recording config into RecordingManager.
    QObject::connect(&prefs, &PreferencesWindow::configSaved,
                     &recording, &RecordingManager::reloadPrefs);
    // Initial sync after prefs load (deferred so loadConfig runs first)
    QTimer::singleShot(0, syncPrefsToOverlay);

    // Tray icon (idle/pill rendering, menu builders, pulse timer) lives in
    // its own class. We connect its action* signals to the same callers the
    // inline menu lambdas used to invoke directly.
    TrayIcon tray;
    tray.initialize();

    // A hotkey rebind in Preferences must reach all three encoders of a chord:
    // the live Carbon hotkeys, the tray menu glyphs, and (already handled) the
    // prefs badges. Re-register + rebuild the menu on save so nothing drifts.
    QObject::connect(&prefs, &PreferencesWindow::configSaved, &tray, &TrayIcon::refreshMenu);
#ifdef Q_OS_MACOS
    QObject::connect(&prefs, &PreferencesWindow::configSaved, &tray, []() { reloadGlobalHotkeys(); });
    // While Preferences is recording a new chord, the live Carbon hotkeys must
    // be released — otherwise pressing an already-bound chord fires the action
    // instead of reaching the recorder. Re-register (from saved config) when
    // capture ends, whether accepted or cancelled.
    QObject::connect(&prefs, &PreferencesWindow::hotkeyCaptureActive, &tray, [](bool active) {
        g_hotkeyCaptureActive = active;
        if (active) {
            unregisterGlobalHotkeys();
        } else {
            unregisterGlobalHotkeys(); // idempotent; guards a double "false"
            reportHotkeyFailures(registerAllChords());
        }
    });
#endif

    // Tray entry points get the same "capture in progress" guard as the
    // hotkeys: OverlayWindow::isBusy() is also true while a capture is pending
    // and the overlay is still hidden, so a second activate would stack a
    // second capture.
    auto trayCaptureBusy = [&]() {
        if (!overlay.isBusy()) return false;
        tray.showMessage("Snapforge", "Capture in progress",
                         QSystemTrayIcon::Information, 2000);
        return true;
    };
    QObject::connect(&tray, &TrayIcon::actionScreenshot, [&]() {
        if (!trayCaptureBusy()) overlay.activate();
    });
    QObject::connect(&tray, &TrayIcon::actionFullscreen, [&]() {
        if (!trayCaptureBusy()) overlay.activateFullscreen();
    });
    QObject::connect(&tray, &TrayIcon::actionRecordToggle, [&]() {
        if (recording.isRecording()) {
            recording.stopRecording();
        } else if (recording.isBusy()) {
            // Finalizing the previous file — a start would be rejected.
            tray.showMessage("Snapforge", "Still finalizing the previous recording",
                             QSystemTrayIcon::Information, 2000);
        } else if (!trayCaptureBusy()) {
            overlay.activateForRecording();
        }
    });
    QObject::connect(&tray, &TrayIcon::actionHistory, [&]() {
        history.refreshHistory();
        history.show();
        history.raise();
        history.activateWindow();
    });
    QObject::connect(&tray, &TrayIcon::actionPreferences, [&]() {
        prefs.show();
        prefs.raise();
        prefs.activateWindow();
    });
    QObject::connect(&tray, &TrayIcon::actionQuit, &app, &QApplication::quit);
    QObject::connect(&tray, &TrayIcon::actionPauseRecording,
                     &recording, &RecordingManager::pauseRecording);
    QObject::connect(&tray, &TrayIcon::actionResumeRecording,
                     &recording, &RecordingManager::resumeRecording);
    QObject::connect(&tray, &TrayIcon::actionStopRecording,
                     &recording, &RecordingManager::stopRecording);

    // Q2: surface invalid-selection feedback (too small, multi-display) via
    // the tray instead of silently dropping.
    QObject::connect(&overlay, &OverlayWindow::regionInvalid,
                     [&tray](const QString &reason) {
        tray.showMessage("Snapforge — Selection invalid",
                         reason,
                         QSystemTrayIcon::Information, 3000);
    });

    // Wire all RecordingManager lifecycle signals → tray feedback + click
    // overlay/tap toggling + clipboard copy on stop + error modal.
    RecordingController recordingController(&recording,
                                            &tray,
                                            &clickTap,
                                            &prefs,
                                            &app);
    Q_UNUSED(recordingController);

#ifdef Q_OS_MACOS
    registerGlobalHotkey();

    // Sleep/wake recovery. macOS can drop Carbon hotkey bindings and leave a
    // capture from before sleep unresolved, which makes every later hotkey look
    // dead. Reset the overlay first, then re-install/rebind the global chords.
    QObject::connect(&sleepObserver, &WorkspaceSleepObserver::systemDidWake,
                     &app, [&overlay]() {
        qInfo("System woke — resetting overlay and re-registering global hotkeys");
        overlay.handleSystemWake();
        reregisterGlobalHotkeys();
    });

    QObject::connect(&app, &QCoreApplication::aboutToQuit, []() {
        // Zero globals BEFORE tearing down the Carbon hotkey registration so
        // any handler invocation racing with shutdown sees null pointers
        // instead of stack objects about to be unwound. The hotkey handler
        // null-checks every global before use.
        g_overlay = nullptr;
        g_recording = nullptr;
        g_history = nullptr;
        g_prefsRef = nullptr;
        unregisterGlobalHotkeys();
        if (g_hotkeyHandler) {
            RemoveEventHandler(g_hotkeyHandler);
            g_hotkeyHandler = nullptr;
        }
    });
#endif

    int rc = app.exec();

    // Non-mac platforms (and as belt-and-braces for mac if aboutToQuit
    // somehow didn't fire) — globals are raw pointers to stack objects that
    // are about to unwind; null them before return.
    g_prefsRef = nullptr;
#ifndef Q_OS_MACOS
    // No-op on non-mac builds: the mac-only globals don't exist here.
#else
    g_overlay = nullptr;
    g_recording = nullptr;
    g_history = nullptr;
#endif

    return rc;
}

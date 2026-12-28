#include "RecordingManager.h"

#include <QDateTime>
#include <QDebug>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonValue>
#include <QPointer>
#include <future>
#include <chrono>
#include <cstdlib>
#include <memory>
#include <thread>

#include "SnapforgeClient.h"

// Quitting mid-finalize waits this long before _Exit. Longer than the Rust worst
// case (25s stop deadline + 5s kill grace + indexing) so Rust gets to clean up.
static constexpr std::chrono::seconds kQuitDeadline{40};

RecordingManager::RecordingManager(QObject *parent)
    : QObject(parent)
    , m_timer(new QTimer(this))
    , m_stopWatchdog(new QTimer(this))
{
    m_timer->setInterval(1000);
    connect(m_timer, &QTimer::timeout, this, &RecordingManager::onTick);
    m_stopWatchdog->setSingleShot(true);
    connect(m_stopWatchdog, &QTimer::timeout, this, &RecordingManager::onStopTimeout);
}

RecordingManager::~RecordingManager()
{
    // Interactive stopRecording() workers may still be finalizing (normally
    // at most one; more only if the watchdog gave up on a wedged one). Wait
    // for them under one shared deadline — letting them run detached past
    // main() would have them calling into Rust statics during process
    // teardown (the exact UB documented below).
    const auto deadline = std::chrono::steady_clock::now() + kQuitDeadline;
    for (StopJob &job : m_stopJobs) {
        if (!job.worker.joinable()) continue;
        if (job.done.wait_until(deadline) == std::future_status::ready) {
            job.worker.join();
        } else {
            qWarning("RecordingManager: in-flight stop did not finalize in time; "
                     "aborting via _Exit to avoid FFI use-after-teardown");
            job.worker.detach();
            std::_Exit(1);
        }
    }
    m_stopJobs.clear();

    // snapforge_record_stop blocks until ffmpeg finalizes the file which can
    // be slow (writing the moov atom for a long recording). Run it on a worker
    // thread so we can apply a deadline. Atomically grab ownership of the
    // handle: if stopRecording() races us, the exchange leaves us with nullptr
    // and we just return.
    void *handle = m_handle.exchange(nullptr);
    if (!handle) {
        return;
    }

    auto donePromise = std::make_shared<std::promise<void>>();
    std::future<void> doneFuture = donePromise->get_future();

    std::thread worker([handle, donePromise]() {
        sf::RecHandle h{handle};
        sf::recordStop(h);
        sf::recordFreeHandle(h);
        donePromise->set_value();
    });

    if (doneFuture.wait_for(kQuitDeadline) == std::future_status::ready) {
        worker.join();
        return;
    }

    // Previously we detached and let main() return, but the detached thread
    // kept calling into Rust statics (LAST_RECORDING_ERROR etc.) while the
    // process was tearing them down — undefined behaviour. _Exit terminates
    // the process immediately without running further destructors or atexit
    // hooks, which is strictly safer than racing teardown order.
    qWarning("RecordingManager: ffmpeg finalize did not complete in time; "
             "aborting via _Exit to avoid FFI use-after-teardown");
    worker.detach();
    std::_Exit(1);
}

bool RecordingManager::isRecording() const
{
    // The Qt wrapper owns the lifecycle: m_handle is atomically nulled the
    // moment a stop begins, so pointer-non-null means "session not yet handed
    // to finalize". It does NOT prove the Rust worker is still alive — that is
    // what onTick()'s recordIsAlive poll is for: a worker that died on its own
    // (ffmpeg crash, disk full, display gone) is detected within ~1s and routed
    // through the normal stop path, which surfaces its error and returns the
    // UI to idle.
    return m_handle.load() != nullptr;
}

bool RecordingManager::isBusy() const
{
    return isRecording() || m_stopping;
}

void RecordingManager::onTick()
{
    void *h = m_handle.load();
    if (h && sf::recordIsAlive(sf::RecHandle{h}) == 0) {
        // The capture/encode worker exited by itself. Go through the normal
        // stop path: recordStop returns the worker's real error, finishStop
        // emits recordingError, and the controller resets the UI to idle.
        // stopRecording's atomic exchange still arbitrates against the dtor.
        qWarning("Recording worker exited unexpectedly; finalizing");
        stopRecording();
    }
}

bool RecordingManager::isPaused() const
{
    return m_paused;
}

QString RecordingManager::outputPath() const
{
    return m_outputPath;
}

int RecordingManager::elapsedSeconds() const
{
    // While running, accumulated + current lap. While paused, only accumulated.
    qint64 total = m_accumulatedMs;
    if (!m_paused && m_elapsed.isValid()) {
        total += m_elapsed.elapsed();
    }
    return static_cast<int>(total / 1000);
}

void RecordingManager::pauseRecording()
{
    void *h = m_handle.load();
    if (!h || m_paused) return;
    if (!sf::recordPause(sf::RecHandle{h})) {
        // Non-fatal: the handle stays alive and the recording continues, so
        // surface a warning instead of recordingError (which resets the UI
        // to idle and hides the stop control while we're still recording).
        emit recordingWarning(QStringLiteral("Failed to pause recording"));
        return;
    }
    // Bank the current lap into accumulated, stop ticking the current lap.
    if (m_elapsed.isValid()) {
        m_accumulatedMs += m_elapsed.elapsed();
    }
    m_elapsed.invalidate();
    m_paused = true;
    emit recordingPaused();
}

void RecordingManager::resumeRecording()
{
    void *h = m_handle.load();
    if (!h || !m_paused) return;
    if (!sf::recordResume(sf::RecHandle{h})) {
        // Non-fatal: still paused but the recording session is alive — see
        // pauseRecording above.
        emit recordingWarning(QStringLiteral("Failed to resume recording"));
        return;
    }
    m_elapsed.start();
    m_paused = false;
    // Any successful resume (manual or wake-triggered) disarms the sleep
    // handler's auto-resume.
    m_autoPausedBySleep = false;
    emit recordingResumed();
}

void RecordingManager::handleSystemSleep()
{
    // Pause only an actively-running recording; a manual pause stays manual
    // (flag untouched) so the wake handler won't resume it.
    if (!isRecording() || m_paused) return;
    pauseRecording();
    // Arm auto-resume only if the pause actually took effect.
    m_autoPausedBySleep = m_paused;
}

void RecordingManager::handleSystemWake()
{
    if (!m_autoPausedBySleep) return;
    m_autoPausedBySleep = false;
    resumeRecording();
}

void RecordingManager::loadPrefsIfNeeded()
{
    if (m_prefsLoaded) return;
    reloadPrefs();
}

void RecordingManager::reloadPrefs()
{
    // Defaults
    m_prefFormat  = QStringLiteral("mp4");
    m_prefFps     = 30;
    m_prefQuality = QStringLiteral("medium");
    m_prefShowClicks = false;
    m_prefAutoCopy = true;

    QByteArray cfg = sf::configLoadJson();
    if (!cfg.isEmpty()) {
        QJsonDocument doc = QJsonDocument::fromJson(cfg);
        m_prefAutoCopy = doc.object().value(QStringLiteral("auto_copy_clipboard")).toBool(true);
        QJsonObject rec = doc.object().value(QStringLiteral("recording")).toObject();
        // Rust serializes enums as unit variants ("Mp4"/"Gif", "Low"/"Medium"/"High").
        QString recFmt = rec.value(QStringLiteral("format")).toString();
        if (recFmt.compare(QStringLiteral("Gif"), Qt::CaseInsensitive) == 0) {
            m_prefFormat = QStringLiteral("gif");
        } else if (recFmt.compare(QStringLiteral("Mp4"), Qt::CaseInsensitive) == 0) {
            m_prefFormat = QStringLiteral("mp4");
        }
        int recFps = rec.value(QStringLiteral("fps")).toInt(0);
        if (recFps >= 1 && recFps <= 240) {
            m_prefFps = recFps;
        }
        QString recQual = rec.value(QStringLiteral("quality")).toString();
        if (recQual.compare(QStringLiteral("Low"), Qt::CaseInsensitive) == 0) {
            m_prefQuality = QStringLiteral("low");
        } else if (recQual.compare(QStringLiteral("High"), Qt::CaseInsensitive) == 0) {
            m_prefQuality = QStringLiteral("high");
        } else if (recQual.compare(QStringLiteral("Medium"), Qt::CaseInsensitive) == 0) {
            m_prefQuality = QStringLiteral("medium");
        }
        m_prefShowClicks = rec.value(QStringLiteral("show_clicks")).toBool();
    }
    m_prefsLoaded = true;
}

void RecordingManager::startRecording(int display, QRect region, QString outputDir)
{
    if (isRecording() || m_stopping) {
        // Non-fatal: the current recording / finalization continues untouched.
        // recordingError here would make RecordingController leave recording
        // state and hide the stop control while the real recording runs on.
        // ponytail: a start during finalization is rejected, not queued.
        emit recordingWarning(m_stopping
            ? QStringLiteral("Still finalizing the previous recording")
            : QStringLiteral("Already recording"));
        return;
    }

    loadPrefsIfNeeded();
    QString fmt     = m_prefFormat;
    int     fps     = m_prefFps;
    QString quality = m_prefQuality;

    // Generate timestamped output path with extension matching selected format.
    // Milliseconds + a -N uniquifier so two recordings started within the same
    // second (or a leftover file) never collide and overwrite each other.
    const QString base = outputDir + QStringLiteral("/recording_")
        + QDateTime::currentDateTime().toString(QStringLiteral("yyyy-MM-dd_HH-mm-ss-zzz"));
    m_outputPath = base + QStringLiteral(".") + fmt;
    for (int n = 1; QFile::exists(m_outputPath) && n < 1000; ++n) {
        m_outputPath = QStringLiteral("%1-%2.%3").arg(base).arg(n).arg(fmt);
    }

    // Build the typed request; the client serializes the JSON internally.
    sf::RecordReq req;
    req.display    = static_cast<uint32_t>(display);
    req.outputPath = m_outputPath;
    req.format     = fmt;
    req.fps        = static_cast<uint32_t>(fps);
    req.quality    = quality;
    req.showClicks = m_prefShowClicks;
    // ffmpegPath left as nullopt -> the client emits a null ffmpeg_path, same
    // as the old QJsonValue::Null we passed.
    if (!region.isNull()) {
        req.region = sf::Region{
            region.x(),
            region.y(),
            static_cast<uint32_t>(region.width()),
            static_cast<uint32_t>(region.height()),
        };
    }
    // Use-case handles history indexing on successful stop. Qt still does its
    // own existence/incomplete-mp4 sanity checks below so the user gets a
    // specific error message instead of a silent skip.
    req.addToHistoryOnStop = true;

    sf::RecHandle newHandle = sf::recordStart(req);
    m_handle.store(newHandle.p);
    if (!newHandle.valid()) {
        QString detail = QStringLiteral("Failed to start recording");
        QString err = sf::lastError();
        if (!err.isEmpty()) {
            detail = QStringLiteral("Recording failed: %1").arg(err);
        }
        emit recordingError(detail);
        return;
    }

    // The core may uniquify the requested name (name-1.ext) — track the file
    // it is really writing, or the post-stop existence / moov checks would
    // inspect the wrong (missing) path and misreport a corrupt recording.
    const QString realPath = sf::recordOutputPath(newHandle);
    if (!realPath.isEmpty()) m_outputPath = realPath;

    m_accumulatedMs = 0;
    m_paused = false;
    m_autoPausedBySleep = false;
    m_elapsed.start();
    m_timer->start();

    qInfo("Recording started: display=%d region=%dx%d format=%s fps=%d quality=%s -> %s",
          display, region.width(), region.height(),
          qUtf8Printable(fmt), fps, qUtf8Printable(quality),
          qUtf8Printable(m_outputPath));
    emit recordingStarted(m_outputPath);
}

void RecordingManager::stopRecording()
{
    // Atomically take ownership; dtor may race us, whoever wins finalizes.
    void *h = m_handle.exchange(nullptr);
    if (!h) {
        return;
    }

    m_timer->stop();
    m_paused = false;
    m_autoPausedBySleep = false;
    // Gate re-entry: the handle is already nulled so isRecording() is false,
    // but a new start must wait until the finalize completes (finishStop /
    // the watchdog clear this). startRecording rejects with a warning meanwhile.
    m_stopping = true;
    const quint64 gen = ++m_stopGen;

    // Collect previous workers whose result was already delivered.
    reapStopJobs();

    // recordStop blocks until ffmpeg finalizes the file, which can take
    // seconds on a long recording — run it off the GUI thread (same reason as
    // the dtor's worker) and marshal the outcome back. The dtor joins this
    // worker before the object dies, so `self` is always valid at invoke time;
    // the queued call itself is dropped by Qt if we're destroyed before it runs.
    auto donePromise = std::make_shared<std::promise<void>>();
    StopJob job;
    job.gen = gen;
    job.done = donePromise->get_future().share();
    QPointer<RecordingManager> self(this);
    const QString path = m_outputPath;
    job.worker = std::thread([self, h, donePromise, gen, path]() {
        // The use-case stop adds the file to history on success (we set
        // add_to_history_on_stop in startRecording). finishStop still
        // validates the file so the user sees a clear error if disk-full /
        // truncation produced an unusable output.
        const bool ok = sf::recordStop(sf::RecHandle{h});
        // lastError is only meaningful right after the failing call — read it
        // here on the worker, not later on the GUI thread.
        const QString err = ok ? QString() : sf::lastError();
        sf::recordFreeHandle(sf::RecHandle{h});
        QMetaObject::invokeMethod(self.data(), [self, gen, ok, err, path]() {
            if (!self) return;
            self->finishStop(gen, ok, err, path);
        }, Qt::QueuedConnection);
        donePromise->set_value();
    });
    m_stopJobs.push_back(std::move(job));

    // UI fallback deadline: the Rust side bounds ffmpeg itself, but if the
    // worker wedges anyway we must not leave the app stuck in "finalizing"
    // with every new recording rejected forever.
    m_stopWatchdog->start(m_stopTimeoutMs);
    emit recordingFinalizing();
}

void RecordingManager::reapStopJobs()
{
    for (auto it = m_stopJobs.begin(); it != m_stopJobs.end();) {
        if (it->done.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
            if (it->worker.joinable()) it->worker.join();
            it = m_stopJobs.erase(it);
        } else {
            ++it;
        }
    }
}

void RecordingManager::onStopTimeout()
{
    if (!m_stopping) return;
    // Abandon (but keep) the wedged worker: it stays in m_stopJobs and is
    // joined when it eventually finishes or bounded by the dtor deadline. Its
    // late result is ignored via the generation check in finishStop.
    m_stopping = false;
    m_stopGen++; // invalidate the in-flight generation
    qCritical("Recording finalize did not complete within %d ms", m_stopTimeoutMs);
    emit recordingError(QStringLiteral(
        "Finalizing the recording is taking too long; giving up. The file may "
        "be incomplete: %1").arg(m_outputPath));
}

// GUI-thread continuation of stopRecording once the worker's recordStop has
// returned. Emits the lifecycle signals and re-opens the start gate.
void RecordingManager::finishStop(quint64 gen, bool ok, const QString &err,
                                  const QString &path)
{
    // The worker posts this right before fulfilling its promise; a blocking
    // join here would be fine but reaping is enough (and never blocks).
    reapStopJobs();
    if (!m_stopping || gen != m_stopGen) {
        qWarning("Late finalize result for %s ignored (watchdog already fired): %s",
                 qUtf8Printable(path), ok ? "ok" : qUtf8Printable(err));
        return;
    }
    m_stopping = false;
    m_stopWatchdog->stop();

    if (!ok) {
        QString detail = QStringLiteral("Recording failed during finalization");
        if (!err.isEmpty()) {
            detail = QStringLiteral("Recording failed: %1").arg(err);
        }
        if (QFileInfo(path).size() > 0 && !sf::isIncompleteMp4(path)) {
            detail += QStringLiteral("\n\nThe part recorded so far was kept: %1").arg(path);
        }
        qCritical("Recording finalize failed: %s", qUtf8Printable(detail));
        emit recordingError(detail);
        return;
    }

    // Guard against "success but the file is empty / gone" — happens when
    // the volume runs out of space mid-record, or when the mp4 is missing its
    // moov atom (truncated container). Delegate the structural check to Rust.
    QFileInfo fi(path);
    if (!fi.exists() || fi.size() == 0) {
        emit recordingError(QStringLiteral("Recording output is empty or missing (disk full?)"));
        return;
    }
    if (sf::isIncompleteMp4(path)) {
        emit recordingError(QStringLiteral("Recording output is corrupt (missing moov atom)"));
        return;
    }

    qInfo("Recording stopped: %s (%lld bytes)",
          qUtf8Printable(path), (long long)fi.size());
    emit recordingStopped(path);
}

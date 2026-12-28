#include "PreferencesWindow.h"

#include <QApplication>
#include <QFileDialog>
#include <QTextStream>
#include <QFrame>
#include <QHBoxLayout>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMessageBox>
#include <QMap>
#include <QProcess>
#include <QScrollArea>
#include <QShowEvent>
#include <QTabWidget>
#include <QTimer>
#include <QPointer>
#include <QVBoxLayout>
#include <QKeyEvent>
#include <QEvent>
#include <QStyle>

#include <QPlainTextEdit>
#include <QClipboard>
#include <QDesktopServices>
#include <QFileInfo>
#include <QScrollBar>
#include <QUrl>

#include "SnapforgeClient.h"
#include "Logger.h"
#include "Shortcuts.h"
#include "HotkeyKeyMap.h"

// ===========================================================================
// Theme colors
// ===========================================================================

struct Theme {
    QString bg, bgPanel, bgCard, bgInput, bgHover, bgActive;
    QString border, borderStrong, borderSubtle;
    QString text, textSec, textMuted, textFaint;
    QString accent, accentBright, accentGlow;
    QString success;
};

static Theme darkTheme() {
    return {
        "#0c0e12", "#13161c", "#191d26", "#151920", "#1c2130", "#1a2540",
        "#262d3d", "#3a4460", "#1e2330",
        "#e8ecf4", "#8b95ab", "#5a6580", "#3d4660",
        "#3b82f6", "#60a5fa", "rgba(59,130,246,0.15)",
        "#22c55e"
    };
}

static Theme lightTheme() {
    return {
        "#ffffff", "#f8f9fb", "#f0f2f5", "#f5f6f8", "#ebedf2", "#e0e8ff",
        "#d0d5dd", "#b0b8c8", "#e8ebf0",
        "#1a1d24", "#4a5060", "#7a8090", "#a0a8b8",
        "#3b82f6", "#2563eb", "rgba(59,130,246,0.08)",
        "#16a34a"
    };
}

static Theme g_theme = darkTheme();

// Stylesheet generators using current theme
static QString windowStyle() {
    return QStringLiteral(
        "PreferencesWindow { background: %1; color: %2; }"
        "QWidget { background: %1; color: %2; "
        "  font-family: -apple-system, system-ui; font-size: 13px; }"
    ).arg(g_theme.bg, g_theme.text);
}

static QString tabStyle() {
    return QStringLiteral(
        "QTabWidget::pane { border: 1px solid %1; border-top: none; }"
        "QTabBar::tab { background: %2; color: %3; padding: 6px 16px;"
        "  border: 1px solid %1; border-bottom: none; margin-right: 1px;"
        "  font-size: 12px; font-family: 'JetBrains Mono', monospace; }"
        "QTabBar::tab:selected { background: %4; color: %5;"
        "  border-bottom: 2px solid %6; }"
        "QTabBar::tab:hover { color: %7; }"
    ).arg(g_theme.border, g_theme.bgCard, g_theme.textMuted,
          g_theme.bg, g_theme.accentBright, g_theme.accent, g_theme.textSec);
}

static QString lineEditStyle() {
    return QStringLiteral(
        "QLineEdit { background: %1; border: 1px solid %2;"
        "  border-radius: 6px; padding: 8px 12px; color: %3; }"
        "QLineEdit:focus { border: 1px solid %4; }"
    ).arg(g_theme.bgInput, g_theme.border, g_theme.text, g_theme.accent);
}

static QString checkBoxStyle() {
    return QStringLiteral(
        "QCheckBox { spacing: 12px; }"
        "QCheckBox::indicator { width: 40px; height: 22px; border-radius: 11px; }"
        "QCheckBox::indicator:unchecked { background: %1; }"
        "QCheckBox::indicator:checked   { background: %2; }"
    ).arg(g_theme.borderStrong, g_theme.accent);
}

static QString sliderStyle() {
    return QStringLiteral(
        "QSlider::groove:horizontal { background: %1; height: 6px; border-radius: 3px; }"
        "QSlider::handle:horizontal { background: %2; width: 16px; height: 16px;"
        "  border-radius: 8px; margin: -5px 0; }"
        "QSlider::sub-page:horizontal { background: %3; border-radius: 3px; }"
    ).arg(g_theme.border, g_theme.accentBright, g_theme.accent);
}

static QString defaultBtnStyle() {
    return QStringLiteral(
        "QPushButton { background: %1; border: 1px solid %2; border-radius: 6px;"
        "  padding: 8px 16px; color: %3; }"
        "QPushButton:hover { background: %4; }"
        "QPushButton:pressed { background: %5; }"
    ).arg(g_theme.bgCard, g_theme.border, g_theme.text,
          g_theme.bgHover, g_theme.bgInput);
}

static QString saveBtnStyle() {
    return QStringLiteral(
        "QPushButton { background: %1; border: none; border-radius: 6px;"
        "  padding: 6px 20px; margin: 4px 0px; color: white; font-weight: 600; font-size: 12px;"
        "  font-family: 'JetBrains Mono', monospace; }"
        "QPushButton:hover { background: %2; }"
        "QPushButton:pressed { background: %3; }"
    ).arg(g_theme.accent, g_theme.accentBright,
          g_theme.accent == "#3b82f6" ? "#2563eb" : "#1d4ed8");
}

static QString resetBtnStyle() {
    return QStringLiteral(
        "QPushButton { background: %1; border: 1px solid %2; border-radius: 6px;"
        "  padding: 7px 16px; color: %3; }"
        "QPushButton:hover { color: %4; border-color: %5; }"
    ).arg(g_theme.bgInput, g_theme.border, g_theme.textSec,
          g_theme.text, g_theme.borderStrong);
}

// Card button styles (format selection)
static QString cardStyle(bool selected) {
    if (selected)
        return QStringLiteral(
            "QPushButton { background: %1; border: 2px solid %2;"
            "  border-radius: 8px; padding: 10px 20px; color: %3; font-weight: 600; }"
            "QPushButton:hover { background: %1; }"
        ).arg(g_theme.accentGlow, g_theme.accent, g_theme.accentBright);
    return QStringLiteral(
        "QPushButton { background: %1; border: 1px solid %2;"
        "  border-radius: 8px; padding: 11px 20px; color: %3; }"
        "QPushButton:hover { color: %4; border-color: %5; }"
    ).arg(g_theme.bgInput, g_theme.border, g_theme.textSec,
          g_theme.text, g_theme.borderStrong);
}

// Pill button styles (FPS / quality)
static QString pillStyle(bool selected) {
    if (selected)
        return QStringLiteral(
            "QPushButton { background: %1; border: 1px solid %2;"
            "  border-radius: 16px; padding: 6px 16px; color: %3; font-weight: 600; }"
            "QPushButton:hover { background: %1; }"
        ).arg(g_theme.accentGlow, g_theme.accent, g_theme.accentBright);
    return QStringLiteral(
        "QPushButton { background: %1; border: 1px solid %2;"
        "  border-radius: 16px; padding: 6px 16px; color: %3; }"
        "QPushButton:hover { color: %4; border-color: %5; }"
    ).arg(g_theme.bgInput, g_theme.border, g_theme.textSec,
          g_theme.text, g_theme.borderStrong);
}

// Badge widget for displaying a shortcut (e.g. "⌘ ⇧ S")
static QWidget *makeBadges(const QString &shortcut, QWidget *parent) {
    QString badgeStyle = QStringLiteral(
        "QLabel { background: %1; border: 1px solid %2; border-radius: 3px; padding: 0px 5px;"
        "  font-size: 10px; font-family: 'JetBrains Mono', Menlo, monospace; color: %3;"
        "  min-width: 12px; }"
    ).arg(g_theme.bgCard, g_theme.border, g_theme.textSec);

    auto *container = new QWidget(parent);
    container->setAttribute(Qt::WA_TransparentForMouseEvents);
    container->setContentsMargins(0, 0, 0, 0);
    container->setFixedHeight(22);
    container->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Fixed);
    auto *row = new QHBoxLayout(container);
    row->setContentsMargins(8, 0, 0, 0);
    row->setSpacing(3);

    if (shortcut.isEmpty()) {
        auto *empty = new QLabel(QStringLiteral("—"), container);
        empty->setStyleSheet(QStringLiteral("QLabel { color: %1; font-size: 12px; background: none; }")
                                 .arg(g_theme.textMuted));
        row->addWidget(empty, 0, Qt::AlignVCenter);
    } else {
        // Split "Cmd+Shift+S" → ["Cmd","Shift","S"] and render each token
        QStringList tokens = shortcut.split('+', Qt::SkipEmptyParts);
        for (const QString &tok : tokens) {
            QString display = tok.trimmed();
            // Map common names to symbols
            if (display.compare("cmd", Qt::CaseInsensitive) == 0 ||
                display.compare("command", Qt::CaseInsensitive) == 0)
                display = QStringLiteral("⌘");
            else if (display.compare("shift", Qt::CaseInsensitive) == 0)
                display = QStringLiteral("⇧");
            else if (display.compare("alt", Qt::CaseInsensitive) == 0 ||
                     display.compare("opt", Qt::CaseInsensitive) == 0 ||
                     display.compare("option", Qt::CaseInsensitive) == 0)
                display = QStringLiteral("⌥");
            else if (display.compare("ctrl", Qt::CaseInsensitive) == 0 ||
                     display.compare("control", Qt::CaseInsensitive) == 0)
                display = QStringLiteral("⌃");
            auto *badge = new QLabel(display, container);
            badge->setStyleSheet(badgeStyle);
            badge->setFixedHeight(20);
            badge->setAlignment(Qt::AlignCenter);
            row->addWidget(badge, 0, Qt::AlignVCenter);
        }
    }
    return container;
}

// Section heading helper
static QLabel *makeSectionLabel(const QString &text, QWidget *parent) {
    auto *lbl = new QLabel(text, parent);
    lbl->setStyleSheet(QStringLiteral(
        "QLabel { font-size: 11px; font-weight: 600; color: %1;"
        "  text-transform: uppercase; letter-spacing: 1px;"
        "  font-family: 'JetBrains Mono', monospace;"
        "  margin-top: 8px; margin-bottom: 4px; background: transparent; }"
    ).arg(g_theme.textMuted));
    return lbl;
}

// Thin separator line
static QFrame *makeSeparator(QWidget *parent) {
    auto *line = new QFrame(parent);
    line->setFrameShape(QFrame::HLine);
    line->setStyleSheet(QStringLiteral("QFrame { background: %1; border: none; max-height: 1px; }").arg(g_theme.borderSubtle));
    return line;
}

// ===========================================================================
// Construction
// ===========================================================================

PreferencesWindow::PreferencesWindow(QWidget *parent)
    : QWidget(parent)
{
    setWindowTitle(QStringLiteral("Snapforge Preferences"));
    resize(620, 560);
    setStyleSheet(windowStyle());
    buildUi();
    // Load the saved config NOW, not on first show: main.cpp reads the
    // getters for every capture from app start, and the window may never be
    // opened in a session.
    loadConfig();
}

// ===========================================================================
// buildUi
// ===========================================================================

void PreferencesWindow::buildUi()
{
    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(0, 0, 0, 0);
    root->setSpacing(0);

    // Tab widget
    m_tabs = new QTabWidget(this);
    m_tabs->setStyleSheet(tabStyle());
    m_tabs->addTab(buildGeneralTab(),     QStringLiteral("General"));
    m_tabs->addTab(buildScreenshotsTab(), QStringLiteral("Screenshots"));
    m_tabs->addTab(buildRecordingTab(),   QStringLiteral("Recording"));
    m_tabs->addTab(buildHotkeysTab(),     QStringLiteral("Hotkeys"));
    m_tabs->addTab(buildPermissionsTab(), QStringLiteral("Permissions"));
    m_tabs->addTab(buildLogsTab(),        QStringLiteral("Logs"));
    root->addWidget(m_tabs, 1);

    // Dark separator
    root->addWidget(makeSeparator(this));

    // Bottom bar
    auto *bar = new QHBoxLayout;
    bar->setContentsMargins(16, 8, 16, 10);
    bar->setSpacing(12);

    m_statusLabel = new QLabel(this);
    m_statusLabel->setAlignment(Qt::AlignLeft | Qt::AlignVCenter);
    m_statusLabel->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 12px; font-family: 'JetBrains Mono', monospace; background: transparent; }"
    ).arg(g_theme.success));

    auto *saveBtn = new QPushButton(QStringLiteral("Save Settings"), this);
    saveBtn->setStyleSheet(saveBtnStyle());
    saveBtn->setDefault(true);

    bar->addWidget(m_statusLabel, 1);
    bar->addWidget(saveBtn);
    root->addLayout(bar);

    connect(saveBtn, &QPushButton::clicked, this, &PreferencesWindow::onSave);
}

// ===========================================================================
// General tab
// ===========================================================================

QWidget *PreferencesWindow::buildGeneralTab()
{
    auto *w = new QWidget;
    w->setStyleSheet("QWidget { background: " + g_theme.bg + "; }");
    auto *form = new QVBoxLayout(w);
    form->setContentsMargins(24, 24, 24, 24);
    form->setSpacing(16);

    // — Save directory —
    form->addWidget(makeSectionLabel(QStringLiteral("Save Location"), w));

    auto *dirRow = new QHBoxLayout;
    dirRow->setSpacing(8);
    m_saveDir = new QLineEdit(w);
    m_saveDir->setPlaceholderText(QStringLiteral("~/Pictures/Snapforge"));
    m_saveDir->setStyleSheet(lineEditStyle());

    auto *browseBtn = new QPushButton(QStringLiteral("Browse..."), w);
    browseBtn->setStyleSheet(defaultBtnStyle());
    browseBtn->setFixedWidth(90);

    dirRow->addWidget(m_saveDir, 1);
    dirRow->addWidget(browseBtn);
    form->addLayout(dirRow);

    // — Appearance —
    form->addWidget(makeSectionLabel(QStringLiteral("Appearance"), w));

    auto *themeRow = new QHBoxLayout;
    themeRow->setSpacing(8);
    auto *themeLbl = new QLabel(QStringLiteral("Theme"), w);
    themeLbl->setStyleSheet(QStringLiteral("QLabel { color: %1; font-size: 14px; background: transparent; }").arg(g_theme.text));
    m_themeCombo = new QComboBox(w);
    m_themeCombo->addItems({"Auto", "Light", "Dark"});
    m_themeCombo->setStyleSheet(
        QStringLiteral(
            "QComboBox { background: %1; border: 1px solid %2; border-radius: 6px;"
            "  padding: 6px 12px; color: %3; font-size: 13px; }"
            "QComboBox:hover { border-color: %4; }"
            "QComboBox::drop-down { border: none; }"
            "QComboBox QAbstractItemView { background: %5; border: 1px solid %2;"
            "  color: %3; selection-background-color: %6; }"
        ).arg(g_theme.bgInput, g_theme.border, g_theme.text,
              g_theme.borderStrong, g_theme.bgCard, g_theme.bgActive)
    );
    m_themeCombo->setFixedWidth(120);
    themeRow->addWidget(themeLbl);
    themeRow->addStretch();
    themeRow->addWidget(m_themeCombo);
    form->addLayout(themeRow);

    connect(m_themeCombo, QOverload<int>::of(&QComboBox::currentIndexChanged),
            this, [this](int) { applyTheme(); });

    form->addWidget(makeSeparator(w));

    // — Behaviour —
    form->addWidget(makeSectionLabel(QStringLiteral("Behaviour"), w));

    const QString cbStyle = checkBoxStyle();

    m_autoCopy = new QCheckBox(QStringLiteral("Auto copy to clipboard"), w);
    m_autoCopy->setStyleSheet(cbStyle);

    m_showNotif = new QCheckBox(QStringLiteral("Show notification"), w);
    m_showNotif->setStyleSheet(cbStyle);

    m_rememberRegion = new QCheckBox(QStringLiteral("Remember last region"), w);
    m_rememberRegion->setStyleSheet(cbStyle);

    form->addWidget(m_autoCopy);
    form->addWidget(m_showNotif);
    form->addWidget(m_rememberRegion);

    form->addStretch();

    connect(browseBtn, &QPushButton::clicked, this, &PreferencesWindow::onBrowseDirectory);

    return w;
}

// ===========================================================================
// Screenshots tab
// ===========================================================================

QWidget *PreferencesWindow::buildScreenshotsTab()
{
    auto *w = new QWidget;
    w->setStyleSheet("QWidget { background: " + g_theme.bg + "; }");
    auto *layout = new QVBoxLayout(w);
    layout->setContentsMargins(24, 24, 24, 24);
    layout->setSpacing(16);

    // — Format —
    layout->addWidget(makeSectionLabel(QStringLiteral("Format"), w));

    auto *fmtRow = new QHBoxLayout;
    fmtRow->setSpacing(8);

    m_screenshotFmtGroup = new QButtonGroup(w);
    m_screenshotFmtGroup->setExclusive(true);

    m_fmtPngBtn  = new QPushButton(QStringLiteral("PNG"),  w);
    m_fmtJpgBtn  = new QPushButton(QStringLiteral("JPG"),  w);
    m_fmtWebpBtn = new QPushButton(QStringLiteral("WebP"), w);
    m_fmtPngBtn->setToolTip(QStringLiteral("PNG — lossless"));
    m_fmtJpgBtn->setToolTip(QStringLiteral("JPG — lossy, uses the quality setting"));
    m_fmtWebpBtn->setToolTip(QStringLiteral("WebP — lossless (quality setting does not apply)"));

    for (auto *btn : {m_fmtPngBtn, m_fmtJpgBtn, m_fmtWebpBtn}) {
        btn->setCheckable(true);
        btn->setFixedWidth(90);
        fmtRow->addWidget(btn);
    }
    m_fmtPngBtn->setChecked(true);
    fmtRow->addStretch();
    layout->addLayout(fmtRow);

    m_screenshotFmtGroup->addButton(m_fmtPngBtn,  0);
    m_screenshotFmtGroup->addButton(m_fmtJpgBtn,  1);
    m_screenshotFmtGroup->addButton(m_fmtWebpBtn, 2);

    // Update styles when selection changes
    auto updateFmtStyles = [this]() {
        m_fmtPngBtn->setStyleSheet(cardStyle(m_fmtPngBtn->isChecked()));
        m_fmtJpgBtn->setStyleSheet(cardStyle(m_fmtJpgBtn->isChecked()));
        m_fmtWebpBtn->setStyleSheet(cardStyle(m_fmtWebpBtn->isChecked()));
        onScreenshotFormatChanged();
    };
    // Initial style
    m_fmtPngBtn->setStyleSheet(cardStyle(true));
    m_fmtJpgBtn->setStyleSheet(cardStyle(false));
    m_fmtWebpBtn->setStyleSheet(cardStyle(false));

    connect(m_screenshotFmtGroup, &QButtonGroup::idClicked, this, [updateFmtStyles](int) {
        updateFmtStyles();
    });

    // — Quality —
    // Only JPG is lossy: PNG and WebP (the encoder writes lossless WebP) both
    // ignore the quality value, so the slider is disabled for them.
    layout->addWidget(makeSectionLabel(QStringLiteral("JPG Quality"), w));

    auto *qualRow = new QHBoxLayout;
    qualRow->setSpacing(12);
    m_quality = new QSlider(Qt::Horizontal, w);
    m_quality->setRange(1, 100);
    m_quality->setValue(90);
    m_quality->setStyleSheet(sliderStyle());
    m_qualityLabel = new QLabel(QStringLiteral("90"), w);
    m_qualityLabel->setFixedWidth(30);
    m_qualityLabel->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-family: 'JetBrains Mono', monospace; background: transparent; }"
    ).arg(g_theme.textSec));
    qualRow->addWidget(m_quality, 1);
    qualRow->addWidget(m_qualityLabel);
    layout->addLayout(qualRow);

    connect(m_quality, &QSlider::valueChanged, this, [this](int v) {
        m_qualityLabel->setText(QString::number(v));
    });

    auto *qualHint = new QLabel(
        QStringLiteral("Applies to JPG only. PNG and WebP are saved lossless."), w);
    qualHint->setWordWrap(true);
    qualHint->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 11px; background: transparent; }").arg(g_theme.textMuted));
    layout->addWidget(qualHint);

    // — Filename pattern —
    layout->addWidget(makeSectionLabel(QStringLiteral("Filename Pattern"), w));

    m_filenamePattern = new QLineEdit(w);
    m_filenamePattern->setPlaceholderText(QStringLiteral("screenshot-{date}-{time}"));
    m_filenamePattern->setStyleSheet(lineEditStyle());
    layout->addWidget(m_filenamePattern);

    auto *patternHint = new QLabel(
        QStringLiteral("Tokens: {date}, {time}. Must not contain / or \\ or \"..\". "
                       "Without {time}, repeated captures get a numbered suffix."), w);
    patternHint->setWordWrap(true);
    patternHint->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 11px; background: transparent; }").arg(g_theme.textMuted));
    layout->addWidget(patternHint);

    layout->addStretch();
    onScreenshotFormatChanged();
    return w;
}

// ===========================================================================
// Recording tab
// ===========================================================================

QWidget *PreferencesWindow::buildRecordingTab()
{
    auto *w = new QWidget;
    w->setStyleSheet("QWidget { background: " + g_theme.bg + "; }");
    auto *layout = new QVBoxLayout(w);
    layout->setContentsMargins(24, 24, 24, 24);
    layout->setSpacing(16);

    // — Format —
    layout->addWidget(makeSectionLabel(QStringLiteral("Format"), w));

    auto *fmtRow = new QHBoxLayout;
    fmtRow->setSpacing(8);

    m_recFmtGroup = new QButtonGroup(w);
    m_recFmtGroup->setExclusive(true);

    m_recMp4Btn = new QPushButton(QStringLiteral("MP4"), w);
    m_recGifBtn = new QPushButton(QStringLiteral("GIF"), w);

    for (auto *btn : {m_recMp4Btn, m_recGifBtn}) {
        btn->setCheckable(true);
        btn->setFixedWidth(90);
        fmtRow->addWidget(btn);
    }
    m_recMp4Btn->setChecked(true);
    fmtRow->addStretch();
    layout->addLayout(fmtRow);

    m_recFmtGroup->addButton(m_recMp4Btn, 0);
    m_recFmtGroup->addButton(m_recGifBtn, 1);

    auto updateRecFmtStyles = [this]() {
        m_recMp4Btn->setStyleSheet(cardStyle(m_recMp4Btn->isChecked()));
        m_recGifBtn->setStyleSheet(cardStyle(m_recGifBtn->isChecked()));
    };
    m_recMp4Btn->setStyleSheet(cardStyle(true));
    m_recGifBtn->setStyleSheet(cardStyle(false));
    connect(m_recFmtGroup, &QButtonGroup::idClicked, this, [updateRecFmtStyles](int) {
        updateRecFmtStyles();
    });

    // — FPS —
    layout->addWidget(makeSectionLabel(QStringLiteral("Frame Rate"), w));

    auto *fpsRow = new QHBoxLayout;
    fpsRow->setSpacing(6);
    m_fpsGroup = new QButtonGroup(w);
    m_fpsGroup->setExclusive(true);

    const int fpsValues[] = {10, 15, 24, 30, 60};
    for (int fps : fpsValues) {
        auto *btn = new QPushButton(QString::number(fps) + QStringLiteral(" fps"), w);
        btn->setCheckable(true);
        if (fps == 30) btn->setChecked(true);
        m_fpsGroup->addButton(btn, fps);
        fpsRow->addWidget(btn);
    }
    fpsRow->addStretch();
    layout->addLayout(fpsRow);

    // Style all fps pills
    auto updateFpsPills = [this]() {
        for (QAbstractButton *btn : m_fpsGroup->buttons())
            btn->setStyleSheet(pillStyle(btn->isChecked()));
    };
    updateFpsPills();
    connect(m_fpsGroup, &QButtonGroup::idClicked, this, [updateFpsPills](int) {
        updateFpsPills();
    });

    // — Quality —
    layout->addWidget(makeSectionLabel(QStringLiteral("Quality"), w));

    auto *qualRow = new QHBoxLayout;
    qualRow->setSpacing(6);
    m_recQualGroup = new QButtonGroup(w);
    m_recQualGroup->setExclusive(true);

    const char *qualNames[] = {"Low", "Medium", "High"};
    for (int i = 0; i < 3; ++i) {
        auto *btn = new QPushButton(QString::fromLatin1(qualNames[i]), w);
        btn->setCheckable(true);
        if (i == 1) btn->setChecked(true);
        m_recQualGroup->addButton(btn, i);
        qualRow->addWidget(btn);
    }
    qualRow->addStretch();
    layout->addLayout(qualRow);

    auto updateQualPills = [this]() {
        for (QAbstractButton *btn : m_recQualGroup->buttons())
            btn->setStyleSheet(pillStyle(btn->isChecked()));
    };
    updateQualPills();
    connect(m_recQualGroup, &QButtonGroup::idClicked, this, [updateQualPills](int) {
        updateQualPills();
    });

    // — Click indicator —
    layout->addWidget(makeSectionLabel(QStringLiteral("Click Indicator"), w));

    m_showClicks = new QCheckBox(QStringLiteral("Show clicks while recording"), w);
    m_showClicks->setStyleSheet(
        QStringLiteral("QCheckBox { color: %1; font-size: 13px; }").arg(g_theme.text));
    layout->addWidget(m_showClicks);

    auto *clickHint = new QLabel(
        QStringLiteral("Draws a brief red ring at each mouse-click location so "
                       "they are visible in the recorded video. Requires Input "
                       "Monitoring permission (System Settings → Privacy & Security)."),
        w);
    clickHint->setWordWrap(true);
    clickHint->setStyleSheet(
        QStringLiteral("QLabel { color: %1; font-size: 11px; }").arg(g_theme.textMuted));
    layout->addWidget(clickHint);

    layout->addStretch();
    return w;
}

// ===========================================================================
// Hotkeys tab
// ===========================================================================

// Canonical hotkey table: section, actionKey, displayName, defaultShortcut.
// Single source of truth shared by buildHotkeysTab (builds the rows) and
// onResetHotkeys (restores defaults) so the two can't drift.
namespace {
struct HotkeyDef {
    const char *section;
    const char *actionKey;
    const char *displayName;
    const char *defaultShortcut;
};
const HotkeyDef kHotkeyDefs[] = {
    // Global
    {"global", "screenshot",  "Screenshot",        "Cmd+Shift+S"},
    {"global", "fullscreen",  "Capture Fullscreen", "Cmd+Shift+F"},
    {"global", "record",      "Record",            "Cmd+Shift+R"},
    {"global", "history",     "History",           "Cmd+Shift+H"},
    {"global", "preferences", "Preferences",       ""},
    // Tools
    {"tools", "arrow",        "Arrow",          "A"},
    {"tools", "rect",         "Rectangle",      "R"},
    {"tools", "circle",       "Circle",         "C"},
    {"tools", "line",         "Line",           "L"},
    {"tools", "dottedline",   "Dotted Line",    "D"},
    {"tools", "freehand",     "Freehand",       "F"},
    {"tools", "text",         "Text",           "T"},
    {"tools", "highlight",    "Highlight",      "H"},
    {"tools", "blur",         "Redact",         "B"},
    {"tools", "steps",        "Steps",          "N"},
    {"tools", "colorpicker",  "Color Picker",   "I"},
    {"tools", "measure",      "Measure",        "M"},
    // Sizes
    {"sizes", "small",        "Small",          "1"},
    {"sizes", "medium",       "Medium",         "2"},
    {"sizes", "large",        "Large",          "3"},
    // Actions
    {"actions", "save",       "Save",           "Cmd+S"},
    {"actions", "copy",       "Copy",           "Cmd+C"},
    {"actions", "undo",       "Undo",           "Cmd+Z"},
    {"actions", "redo",       "Redo",           "Cmd+Shift+Z"},
    {"actions", "cancel",     "Cancel",         "Escape"},
    {"actions", "forcequit",  "Force Quit",     "Cmd+Shift+C"},
};

QString defaultShortcutFor(const QString &section, const QString &actionKey)
{
    for (const HotkeyDef &d : kHotkeyDefs) {
        if (section == QLatin1String(d.section) && actionKey == QLatin1String(d.actionKey))
            return QString::fromLatin1(d.defaultShortcut);
    }
    return {};
}
} // namespace

QWidget *PreferencesWindow::buildHotkeysTab()
{
    // Outer scroll area
    auto *scroll = new QScrollArea;
    scroll->setWidgetResizable(true);
    scroll->setFrameShape(QFrame::NoFrame);
    scroll->setStyleSheet(QStringLiteral(
        "QScrollArea { background: %1; border: none; }"
        "QScrollBar:vertical { background: %2; width: 8px; }"
        "QScrollBar::handle:vertical { background: %3; border-radius: 4px; min-height: 20px; }"
        "QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }"
    ).arg(g_theme.bg, g_theme.bgPanel, g_theme.borderStrong));

    auto *w = new QWidget;
    w->setStyleSheet("QWidget { background: " + g_theme.bg + "; }");
    auto *layout = new QVBoxLayout(w);
    layout->setContentsMargins(20, 20, 20, 20);
    layout->setSpacing(0);

    static const struct { const char *key; const char *label; } sectionLabels[] = {
        {"global",  "GLOBAL SHORTCUTS"},
        {"tools",   "ANNOTATION TOOLS"},
        {"sizes",   "STROKE SIZE"},
        {"actions", "OVERLAY ACTIONS"},
    };

    m_hotkeyRows.clear();
    const char *lastSection = nullptr;

    for (const HotkeyDef &def : kHotkeyDefs) {
        // Section heading
        if (lastSection == nullptr || strcmp(def.section, lastSection) != 0) {
            lastSection = def.section;
            if (m_hotkeyRows.size() > 0) {
                layout->addSpacing(20);
            }
            for (const auto &sl : sectionLabels) {
                if (strcmp(sl.key, def.section) == 0) {
                    auto *sectionLbl = new QLabel(QString::fromLatin1(sl.label), w);
                    sectionLbl->setStyleSheet(QStringLiteral(
                        "QLabel { color: %1; font-size: 10px; font-weight: 700;"
                        "  letter-spacing: 1.5px; background: transparent;"
                        "  font-family: 'JetBrains Mono', Menlo, monospace;"
                        "  padding-bottom: 6px; }").arg(g_theme.textFaint));
                    layout->addWidget(sectionLbl);
                    // Column header
                    auto *hdr = new QWidget(w);
                    hdr->setFixedHeight(28);
                    hdr->setStyleSheet("QWidget { background: transparent; }");
                    auto *hdrLayout = new QHBoxLayout(hdr);
                    hdrLayout->setContentsMargins(14, 0, 14, 0);
                    hdrLayout->setSpacing(8);
                    const QString hdrStyle = QStringLiteral(
                        "QLabel { color: %1; font-size: 10px;"
                        " font-family: 'JetBrains Mono', monospace; background: transparent; }")
                        .arg(g_theme.textFaint);
                    auto *hAction = new QLabel(
                        strcmp(def.section, "tools") == 0 ? QStringLiteral("Tool") :
                        strcmp(def.section, "sizes") == 0 ? QStringLiteral("Size") :
                        QStringLiteral("Action"), hdr);
                    hAction->setStyleSheet(hdrStyle);
                    hAction->setFixedWidth(150);
                    auto *hShortcut = new QLabel(QStringLiteral("Shortcut"), hdr);
                    hShortcut->setStyleSheet(hdrStyle);
                    hdrLayout->addWidget(hAction);
                    hdrLayout->addWidget(hShortcut, 1);
                    hdrLayout->addSpacing(80); // space for Change button column
                    layout->addWidget(hdr);
                    // Separator under header
                    auto *sep = new QFrame(w);
                    sep->setFrameShape(QFrame::HLine);
                    sep->setStyleSheet(QStringLiteral(
                        "QFrame { background: %1; border: none; max-height: 1px; }").arg(g_theme.border));
                    layout->addWidget(sep);
                    break;
                }
            }
        }

        HotkeyRow row;
        row.section     = QString::fromLatin1(def.section);
        row.actionKey   = QString::fromLatin1(def.actionKey);
        row.displayName = QString::fromLatin1(def.displayName);
        row.shortcut    = QString::fromLatin1(def.defaultShortcut);
        row.recording   = false;

        // Each row is a flat widget with a bottom border
        auto *rowWidget = new QWidget(w);
        rowWidget->setStyleSheet(
            "QWidget { background: transparent; }");
        rowWidget->setFixedHeight(40);

        auto *rowLayout = new QHBoxLayout(rowWidget);
        rowLayout->setContentsMargins(14, 0, 14, 0);
        rowLayout->setSpacing(8);

        // Action label
        auto *nameLabel = new QLabel(row.displayName, rowWidget);
        nameLabel->setStyleSheet(QStringLiteral(
            "QLabel { color: %1; font-size: 13px; font-weight: 450;"
            "  background: transparent; }").arg(g_theme.text));
        nameLabel->setFixedWidth(150);

        // Badge widget (shortcut display)
        row.badgeWidget = makeBadges(row.shortcut, rowWidget);

        // Change button
        int rowIndex = m_hotkeyRows.size();
        auto *changeBtn = new QPushButton(QStringLiteral("Change"), rowWidget);
        changeBtn->setStyleSheet(QStringLiteral(
            "QPushButton { background: transparent; border: 1px solid %1;"
            "  border-radius: 4px; padding: 3px 12px; color: %2; font-size: 10px;"
            "  font-family: 'JetBrains Mono', monospace; }"
            "QPushButton:hover { color: %3; border-color: %4;"
            "  background: %5; }")
            .arg(g_theme.border, g_theme.textMuted, g_theme.accentBright,
                 g_theme.accent, g_theme.accentGlow));
        changeBtn->setFixedWidth(70);
        row.changeBtn = changeBtn;

        rowLayout->addWidget(nameLabel);
        rowLayout->addWidget(row.badgeWidget, 0, Qt::AlignVCenter);
        rowLayout->addStretch(1);
        rowLayout->addWidget(changeBtn);

        layout->addWidget(rowWidget);

        // Thin separator between rows
        auto *rowSep = new QFrame(w);
        rowSep->setFrameShape(QFrame::HLine);
        rowSep->setStyleSheet(QStringLiteral(
            "QFrame { background: %1; border: none; max-height: 1px; }").arg(g_theme.borderSubtle));
        layout->addWidget(rowSep);

        m_hotkeyRows.append(row);

        connect(changeBtn, &QPushButton::clicked, this, [this, rowIndex]() {
            if (m_recordingRowIndex == rowIndex) {
                stopRecording(rowIndex, false);
            } else {
                startRecording(rowIndex);
            }
        });
    }

    layout->addStretch();

    // Reset button — left aligned
    layout->addSpacing(16);
    auto *resetBtn = new QPushButton(QStringLiteral("Reset All to Defaults"), w);
    resetBtn->setStyleSheet(resetBtnStyle());

    auto *btnRow = new QHBoxLayout;
    btnRow->addWidget(resetBtn);
    btnRow->addStretch();
    layout->addLayout(btnRow);

    connect(resetBtn, &QPushButton::clicked, this, &PreferencesWindow::onResetHotkeys);

    scroll->setWidget(w);
    scroll->installEventFilter(this);

    return scroll;
}

// ===========================================================================
// Permissions tab
// ===========================================================================

QWidget *PreferencesWindow::buildPermissionsTab()
{
    auto *w = new QWidget;
    w->setStyleSheet("QWidget { background: " + g_theme.bg + "; }");
    auto *form = new QVBoxLayout(w);
    form->setContentsMargins(24, 24, 24, 24);
    form->setSpacing(16);

    form->addWidget(makeSectionLabel(QStringLiteral("Screen Recording"), w));

    auto *desc = new QLabel(
        QStringLiteral("Required to capture your screen for screenshots and recordings. "
                       "macOS only shows the system prompt once per app install — if you "
                       "denied it earlier, use \"Open System Settings\" to grant access "
                       "manually."),
        w);
    desc->setWordWrap(true);
    desc->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 12px; background: transparent; }"
    ).arg(g_theme.textMuted));
    form->addWidget(desc);

    // Status badge (green=granted, red=denied/unknown).
    auto *statusRow = new QHBoxLayout;
    statusRow->setSpacing(8);
    auto *statusLbl = new QLabel(QStringLiteral("Status:"), w);
    statusLbl->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 13px; background: transparent; }"
    ).arg(g_theme.text));
    m_screenRecStatusBadge = new QLabel(QStringLiteral("Checking..."), w);
    m_screenRecStatusBadge->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 13px; font-weight: 600; background: transparent; }"
    ).arg(g_theme.textMuted));
    statusRow->addWidget(statusLbl);
    statusRow->addWidget(m_screenRecStatusBadge);
    statusRow->addStretch();
    form->addLayout(statusRow);

    // Help text shown only when permission is missing.
    m_screenRecHelpText = new QLabel(w);
    m_screenRecHelpText->setWordWrap(true);
    m_screenRecHelpText->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 12px; background: transparent; }"
    ).arg(g_theme.textMuted));
    m_screenRecHelpText->setVisible(false);
    form->addWidget(m_screenRecHelpText);

    // Action buttons.
    auto *btnRow = new QHBoxLayout;
    btnRow->setSpacing(8);

    m_screenRecRequestBtn = new QPushButton(QStringLiteral("Request Permission"), w);
    m_screenRecRequestBtn->setStyleSheet(defaultBtnStyle());
    connect(m_screenRecRequestBtn, &QPushButton::clicked, this, [this]() {
        // Triggers the system prompt the first time; subsequent calls are
        // no-ops at the OS level (the platform only asks once per bundle).
        sf::requestPermission();
        refreshPermissionStatus();
    });

    m_screenRecOpenSettingsBtn = new QPushButton(QStringLiteral("Open System Settings"), w);
    m_screenRecOpenSettingsBtn->setStyleSheet(defaultBtnStyle());
    connect(m_screenRecOpenSettingsBtn, &QPushButton::clicked, this, []() {
        // Deep-link to the Screen Recording pane. URL scheme is documented
        // for the new System Settings app (macOS 13+); on older systems it
        // falls back to opening the top-level Privacy pane.
        QProcess::startDetached(
            QStringLiteral("open"),
            {QStringLiteral("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")}
        );
    });

    m_screenRecRefreshBtn = new QPushButton(QStringLiteral("Refresh Status"), w);
    m_screenRecRefreshBtn->setStyleSheet(defaultBtnStyle());
    connect(m_screenRecRefreshBtn, &QPushButton::clicked,
            this, &PreferencesWindow::refreshPermissionStatus);

    btnRow->addWidget(m_screenRecRequestBtn);
    btnRow->addWidget(m_screenRecOpenSettingsBtn);
    btnRow->addWidget(m_screenRecRefreshBtn);
    btnRow->addStretch();
    form->addLayout(btnRow);

    form->addWidget(makeSeparator(w));

    // Note on accessibility (used by click tracking overlay).
    form->addWidget(makeSectionLabel(QStringLiteral("Accessibility (Optional)"), w));
    auto *axDesc = new QLabel(
        QStringLiteral("Needed only if you enable click visualisation in recordings. "
                       "Grant via System Settings → Privacy & Security → Accessibility."),
        w);
    axDesc->setWordWrap(true);
    axDesc->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 12px; background: transparent; }"
    ).arg(g_theme.textMuted));
    form->addWidget(axDesc);

    auto *axBtn = new QPushButton(QStringLiteral("Open Accessibility Settings"), w);
    axBtn->setStyleSheet(defaultBtnStyle());
    connect(axBtn, &QPushButton::clicked, []() {
        QProcess::startDetached(
            QStringLiteral("open"),
            {QStringLiteral("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")}
        );
    });
    auto *axBtnRow = new QHBoxLayout;
    axBtnRow->addWidget(axBtn);
    axBtnRow->addStretch();
    form->addLayout(axBtnRow);

    form->addStretch();
    return w;
}

void PreferencesWindow::refreshPermissionStatus()
{
    if (!m_screenRecStatusBadge) return;
    const bool granted = sf::hasPermission();
    if (granted) {
        m_screenRecStatusBadge->setText(QStringLiteral("Granted"));
        m_screenRecStatusBadge->setStyleSheet(QStringLiteral(
            "QLabel { color: %1; font-size: 13px; font-weight: 600; background: transparent; }"
        ).arg(g_theme.success));
        if (m_screenRecHelpText) m_screenRecHelpText->setVisible(false);
        if (m_screenRecRequestBtn) m_screenRecRequestBtn->setEnabled(false);
    } else {
        m_screenRecStatusBadge->setText(QStringLiteral("Not Granted"));
        // ponytail: semantic status red (like logLevelColor's error/warn hues)
        // stays literal — it reads fine on both themes.
        m_screenRecStatusBadge->setStyleSheet(QStringLiteral(
            "QLabel { color: #ef4444; font-size: 13px; font-weight: 600; background: transparent; }"
        ));
        if (m_screenRecHelpText) {
            m_screenRecHelpText->setText(QStringLiteral(
                "Click \"Request Permission\" to trigger the macOS prompt. If nothing "
                "happens (already-denied apps don't re-prompt), open System Settings, "
                "enable Snapforge under Screen & System Audio Recording, then come back "
                "and click \"Refresh Status\"."
            ));
            m_screenRecHelpText->setVisible(true);
        }
        if (m_screenRecRequestBtn) m_screenRecRequestBtn->setEnabled(true);
    }
}

// ===========================================================================
// Event overrides
// ===========================================================================

void PreferencesWindow::showEvent(QShowEvent *event)
{
    QWidget::showEvent(event);
    // Reload only on an app-initiated show (tray / hotkey reopening a closed
    // window). Spontaneous shows — un-minimise, Space switch, the window
    // server re-exposing it — must not wipe edits the user hasn't saved yet.
    if (!event->spontaneous())
        loadConfig();
    // TCC state can change while the window is hidden (user toggles in System
    // Settings); re-query on every show so the badge is never stale.
    refreshPermissionStatus();
}

void PreferencesWindow::hideEvent(QHideEvent *event)
{
    // Make sure we don't leak a keyboard grab if the window is hidden while
    // the user was mid-recording a hotkey.
    if (m_recordingRowIndex >= 0) {
        stopRecording(m_recordingRowIndex, false);
    }
    QWidget::hideEvent(event);
}

void PreferencesWindow::closeEvent(QCloseEvent *event)
{
    if (m_recordingRowIndex >= 0) {
        stopRecording(m_recordingRowIndex, false);
    }
    QWidget::closeEvent(event);
}

bool PreferencesWindow::eventFilter(QObject *obj, QEvent *event)
{
    if (event->type() == QEvent::KeyPress && m_recordingRowIndex >= 0) {
        auto *ke = static_cast<QKeyEvent *>(event);
        int key = ke->key();

        if (key == Qt::Key_Escape) {
            stopRecording(m_recordingRowIndex, false);
            return true;
        }
        // Ignore lone modifier presses
        if (key == Qt::Key_Control || key == Qt::Key_Shift ||
            key == Qt::Key_Alt    || key == Qt::Key_Meta) {
            return false;
        }
        const QString newShortcut =
            formatKeyToShortcut(key, ke->modifiers(), ke->nativeVirtualKey());
        if (newShortcut.isEmpty()) {
            // Unrepresentable key — keep listening rather than recording junk.
            showStatus(QStringLiteral("That key can't be used as a shortcut."), true);
            return true;
        }
        stopRecording(m_recordingRowIndex, true, newShortcut);
        return true;
    }
    return QWidget::eventFilter(obj, event);
}

// ===========================================================================
// Hotkey recording helpers
// ===========================================================================

void PreferencesWindow::startRecording(int rowIndex)
{
    // Cancel any existing recording
    if (m_recordingRowIndex >= 0 && m_recordingRowIndex != rowIndex) {
        stopRecording(m_recordingRowIndex, false);
    }

    m_recordingRowIndex = rowIndex;
    HotkeyRow &row = m_hotkeyRows[rowIndex];
    row.recording = true;

    row.changeBtn->setText(QStringLiteral("Press a key..."));
    row.changeBtn->setStyleSheet(QStringLiteral(
        "QPushButton { background: %1; border: 1px solid %2;"
        "  border-radius: 5px; padding: 4px 12px; color: %3; font-size: 12px;"
        "  font-family: 'JetBrains Mono', monospace; }")
        .arg(g_theme.accentGlow, g_theme.accent, g_theme.accentBright));
    row.changeBtn->setFixedWidth(110);

    // Grab keyboard focus
    grabKeyboard();
    installEventFilter(this);
    emit hotkeyCaptureActive(true);
}

void PreferencesWindow::stopRecording(int rowIndex, bool accept, const QString &newShortcut)
{
    if (rowIndex < 0 || rowIndex >= m_hotkeyRows.size()) return;

    const bool wasCapturing = m_recordingRowIndex >= 0;
    HotkeyRow &row = m_hotkeyRows[rowIndex];
    row.recording = false;

    if (accept && !newShortcut.isEmpty()) {
        row.shortcut = newShortcut;
        refreshBadge(rowIndex);
    }

    row.changeBtn->setText(QStringLiteral("Change"));
    row.changeBtn->setStyleSheet(QStringLiteral(
        "QPushButton { background: %1; border: 1px solid %2;"
        "  border-radius: 5px; padding: 4px 12px; color: %3; font-size: 12px;"
        "  font-family: 'JetBrains Mono', monospace; }"
        "QPushButton:hover { color: %4; border-color: %5; background: %6; }")
        .arg(g_theme.bgInput, g_theme.border, g_theme.textMuted,
             g_theme.accentBright, g_theme.accent, g_theme.accentGlow));
    row.changeBtn->setFixedWidth(80);

    m_recordingRowIndex = -1;
    releaseKeyboard();
    if (wasCapturing)
        emit hotkeyCaptureActive(false);
}

void PreferencesWindow::refreshBadge(int rowIndex)
{
    HotkeyRow &row = m_hotkeyRows[rowIndex];
    if (!row.badgeWidget) return;

    // Rebuild by swapping in a fresh makeBadges() widget rather than
    // re-implementing the token→glyph rendering — that inline copy drifted
    // from makeBadges (different padding/colors). One renderer, one look.
    QWidget *parent = row.badgeWidget->parentWidget();
    auto *rowLayout = parent ? qobject_cast<QHBoxLayout *>(parent->layout()) : nullptr;
    if (!rowLayout) return;

    int idx = rowLayout->indexOf(row.badgeWidget);
    rowLayout->removeWidget(row.badgeWidget);
    row.badgeWidget->deleteLater();

    row.badgeWidget = makeBadges(row.shortcut, parent);
    rowLayout->insertWidget(idx < 0 ? 1 : idx, row.badgeWidget, 0, Qt::AlignVCenter);
}

// Convert Qt key + modifiers to a shortcut string like "Cmd+Shift+S". Token
// names must stay parseable by shortcuts::toQtKey / toCarbon.
QString PreferencesWindow::formatKeyToShortcut(int key, Qt::KeyboardModifiers mods,
                                               quint32 nativeVirtualKey)
{
    if (key == 0 || key == Qt::Key_unknown)
        return {};
    if (key == Qt::Key_Control || key == Qt::Key_Shift || key == Qt::Key_Alt ||
        key == Qt::Key_Meta || key == Qt::Key_CapsLock)
        return {};

    // Shift+1 arrives as Key_Exclam on macOS; record the physical key instead
    // so the chord round-trips through the keycode-based parsers.
    key = hotkeykeymap::unshiftedKey(key, mods, nativeVirtualKey);

    QStringList parts;
    // Qt swaps Command/Control on macOS: ⌘ is ControlModifier and the
    // physical ⌃ key is MetaModifier (see shortcuts::toQtKey).
    if (mods & Qt::ControlModifier) parts << QStringLiteral("Cmd");
    if (mods & Qt::MetaModifier)    parts << QStringLiteral("Ctrl");
    if (mods & Qt::AltModifier)     parts << QStringLiteral("Alt");
    if (mods & Qt::ShiftModifier)   parts << QStringLiteral("Shift");

    QString keyName;
    switch (key) {
    case Qt::Key_Escape:    keyName = QStringLiteral("Escape");    break;
    case Qt::Key_Return:
    case Qt::Key_Enter:     keyName = QStringLiteral("Enter");     break;
    case Qt::Key_Backspace: keyName = QStringLiteral("Backspace"); break;
    case Qt::Key_Delete:    keyName = QStringLiteral("Delete");    break;
    case Qt::Key_Tab:
    case Qt::Key_Backtab:   keyName = QStringLiteral("Tab");       break;
    case Qt::Key_Space:     keyName = QStringLiteral("Space");     break;
    case Qt::Key_Comma:     keyName = QStringLiteral(",");         break;
    // '+' is the chord separator, so the plus key is spelled "Plus".
    case Qt::Key_Plus:      keyName = QStringLiteral("Plus");      break;
    case Qt::Key_Left:      keyName = QStringLiteral("Left");      break;
    case Qt::Key_Right:     keyName = QStringLiteral("Right");     break;
    case Qt::Key_Up:        keyName = QStringLiteral("Up");        break;
    case Qt::Key_Down:      keyName = QStringLiteral("Down");      break;
    case Qt::Key_Home:      keyName = QStringLiteral("Home");      break;
    case Qt::Key_End:       keyName = QStringLiteral("End");       break;
    case Qt::Key_PageUp:    keyName = QStringLiteral("PageUp");    break;
    case Qt::Key_PageDown:  keyName = QStringLiteral("PageDown");  break;
    default:
        keyName = QKeySequence(key).toString(QKeySequence::PortableText);
        break;
    }
    // Anything QKeySequence renders with a separator inside it can't be
    // represented as a single token.
    if (keyName.isEmpty() || (keyName.size() > 1 && keyName.contains(QLatin1Char('+'))))
        return {};
    parts << keyName;
    return parts.join(QLatin1Char('+'));
}

// ===========================================================================
// Slots
// ===========================================================================

void PreferencesWindow::onBrowseDirectory()
{
    QString dir = QFileDialog::getExistingDirectory(
        this,
        QStringLiteral("Select Save Directory"),
        m_saveDir->text().isEmpty() ? QDir::homePath() : m_saveDir->text());
    if (!dir.isEmpty()) {
        m_saveDir->setText(dir);
    }
}

void PreferencesWindow::onScreenshotFormatChanged()
{
    // Only JPG (id 1) is lossy; PNG and WebP are written lossless.
    bool needsQuality = (m_screenshotFmtGroup &&
                         m_screenshotFmtGroup->checkedId() == 1);
    if (m_quality) m_quality->setEnabled(needsQuality);
    if (m_qualityLabel) m_qualityLabel->setEnabled(needsQuality);
}

void PreferencesWindow::onResetHotkeys()
{
    for (int i = 0; i < (int)m_hotkeyRows.size(); ++i) {
        HotkeyRow &row = m_hotkeyRows[i];
        for (const HotkeyDef &d : kHotkeyDefs) {
            if (row.section == QString::fromLatin1(d.section) &&
                row.actionKey == QString::fromLatin1(d.actionKey)) {
                row.shortcut = QString::fromLatin1(d.defaultShortcut);
                refreshBadge(i);
                break;
            }
        }
    }
    showStatus(QStringLiteral("Hotkeys reset to defaults (not saved yet)."), false);
}

void PreferencesWindow::showStatus(const QString &text, bool error, int clearAfterMs)
{
    if (!m_statusLabel) return;
    m_statusLabel->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 12px; font-family: 'JetBrains Mono', monospace; background: transparent; }"
    ).arg(error ? QStringLiteral("#ef4444") : g_theme.success));
    m_statusLabel->setText(text);
    if (clearAfterMs > 0) {
        QPointer<QLabel> label(m_statusLabel);
        QTimer::singleShot(clearAfterMs, this, [label, text]() {
            // Only clear our own message, not a newer one.
            if (label && label->text() == text) label->clear();
        });
    }
}

// Canonical identity of a chord for duplicate detection: the parsed key +
// modifier set, so "cmd+shift+s", "Shift+Cmd+S" and "Cmd+Shift+S" collide.
static QString chordIdentity(const QString &chord)
{
    int key = 0;
    Qt::KeyboardModifiers mods;
    if (shortcuts::toQtKey(chord, &key, &mods))
        return QStringLiteral("%1:%2").arg(int(mods)).arg(key);
    return chord.trimmed().toUpper();
}

QString PreferencesWindow::validateBeforeSave() const
{
    QStringList problems;

    for (const HotkeyRow &row : m_hotkeyRows) {
        if (row.shortcut.isEmpty()) continue;
        const QString label = row.displayName + QStringLiteral(" (") + row.shortcut + QStringLiteral(")");
        if (row.section == QLatin1String("global")) {
            // System-wide Carbon hotkeys: need a real modifier and a key the
            // registration path can map, or they silently never register.
            if (shortcuts::isAppSettingsChord(row.shortcut)) {
                problems << QStringLiteral("Global shortcut %1 would stop ⌘, from opening "
                                           "Settings in other apps.").arg(label);
            } else if (!shortcuts::isValidGlobalChord(row.shortcut)) {
                problems << QStringLiteral("Global shortcut %1 must include ⌘, ⌃ or ⌥ "
                                           "and a supported key.").arg(label);
            }
            continue;
        }
        // Overlay-local rows (tools / sizes / actions).
        int key = 0;
        Qt::KeyboardModifiers mods;
        if (!shortcuts::toQtKey(row.shortcut, &key, &mods)) {
            problems << QStringLiteral("%1 is not a recognised shortcut.").arg(label);
            continue;
        }
        if (key == Qt::Key_Return || key == Qt::Key_Enter) {
            problems << QStringLiteral("%1: Enter is reserved by the capture overlay "
                                       "(confirm region).").arg(label);
        }
        const bool isCancelRow = row.section == QLatin1String("actions") &&
                                 row.actionKey == QLatin1String("cancel");
        if (key == Qt::Key_Escape && !isCancelRow) {
            problems << QStringLiteral("%1: Escape always cancels the capture overlay.").arg(label);
        }
    }

    // Duplicate bindings. Every section is live at once (global chords fire
    // even while the overlay is up; tools/sizes/actions all apply inside it),
    // so two actions on one chord always means one never fires. Compare the
    // parsed identity so case / token order can't hide a duplicate.
    QMap<QString, QStringList> buckets; // identity -> "section: action (chord)"
    for (const HotkeyRow &row : m_hotkeyRows) {
        if (row.shortcut.isEmpty()) continue;
        buckets[chordIdentity(row.shortcut)]
            << (row.section + QStringLiteral(": ") + row.displayName
                + QStringLiteral(" (") + row.shortcut + QStringLiteral(")"));
    }
    for (auto it = buckets.constBegin(); it != buckets.constEnd(); ++it) {
        if (it.value().size() > 1) {
            problems << (QStringLiteral("Same shortcut bound more than once: ")
                         + it.value().join(QStringLiteral(", ")));
        }
    }

    // Filename pattern must stay a single file name inside the save dir.
    const QString pattern = m_filenamePattern ? m_filenamePattern->text() : QString();
    if (pattern.contains(QLatin1Char('/')) || pattern.contains(QLatin1Char('\\')) ||
        pattern.contains(QStringLiteral(".."))) {
        problems << QStringLiteral("Filename pattern must not contain \"/\", \"\\\" or \"..\".");
    }

    return problems.join(QLatin1Char('\n'));
}

void PreferencesWindow::onSave()
{
    const QString problems = validateBeforeSave();
    if (!problems.isEmpty()) {
        showStatus(QStringLiteral("Not saved — see the error details."), true, 6000);
        QMessageBox::warning(this,
            QStringLiteral("Can't save settings"),
            QStringLiteral("Please fix the following before saving:\n\n") + problems);
        return;
    }
    if (!saveConfig())
        return;
    const QString pattern = m_filenamePattern ? m_filenamePattern->text().trimmed() : QString();
    if (!pattern.isEmpty() && !pattern.contains(QStringLiteral("{time}"))) {
        showStatus(QStringLiteral("Saved. Tip: add {time} to the filename pattern — "
                                  "otherwise captures get numbered suffixes."), false, 6000);
    }
    emit configSaved();
}

// ===========================================================================
// Theme
// ===========================================================================

void PreferencesWindow::applyTheme()
{
    if (!m_themeCombo) return;

    int idx = m_themeCombo->currentIndex();
    Theme next;
    if (idx == 0) {
        // Auto — detect system appearance
#ifdef Q_OS_MACOS
        // Check macOS dark mode
        QPalette pal = QApplication::palette();
        bool sysDark = pal.color(QPalette::Window).lightness() < 128;
        next = sysDark ? darkTheme() : lightTheme();
#else
        next = darkTheme();
#endif
    } else if (idx == 1) {
        next = lightTheme();
    } else {
        next = darkTheme();
    }

    // bg differs between the two palettes, so it's a sufficient identity.
    const bool changed = next.bg != g_theme.bg;
    g_theme = next;

    // Re-apply the window stylesheet — this cascades to all children
    setStyleSheet(windowStyle());

    if (!changed) {
        // Same palette: nothing baked into the children is stale.
        update();
        return;
    }

    // Every tab baked the previous g_theme into its children's own
    // setStyleSheet() strings at construction; restyling only the root left
    // them dark forever (the "light theme does nothing" bug). Rebuild the tab
    // contents with the new theme, preserving tab index + unsaved edits.
    rebuildThemedUi();
}

void PreferencesWindow::rebuildThemedUi()
{
    // Abort an in-flight hotkey capture — its row widgets are about to die
    // (also releases the keyboard grab).
    if (m_recordingRowIndex >= 0)
        stopRecording(m_recordingRowIndex, false);

    // ---- Snapshot visible tab + unsaved edits --------------------------
    const int     tabIdx     = m_tabs ? m_tabs->currentIndex() : 0;
    const QString saveDir    = m_saveDir->text();
    const bool    autoCopy   = m_autoCopy->isChecked();
    const bool    showNotif  = m_showNotif->isChecked();
    const bool    remember   = m_rememberRegion->isChecked();
    const int     themeIdx   = m_themeCombo->currentIndex();
    const int     fmtId      = m_screenshotFmtGroup->checkedId();
    const int     quality    = m_quality->value();
    const QString pattern    = m_filenamePattern->text();
    const bool    recGif     = m_recGifBtn->isChecked();
    const int     fpsId      = m_fpsGroup->checkedId();
    const int     recQualId  = m_recQualGroup->checkedId();
    const bool    showClicks = m_showClicks->isChecked();
    QStringList shortcuts;
    for (const HotkeyRow &row : m_hotkeyRows)
        shortcuts << row.shortcut;
    const int     logFilter  = m_logLevelFilter ? m_logLevelFilter->currentIndex() : 0;
    const QString logSearch  = m_logSearch ? m_logSearch->text() : QString();
    const bool    logScroll  = !m_logAutoScroll || m_logAutoScroll->isChecked();

    // ---- Tear down ------------------------------------------------------
    // deleteLater, not delete: applyTheme can be reached from a signal of a
    // widget we are destroying (the theme combo itself).
    const auto kids = findChildren<QWidget *>(QString(), Qt::FindDirectChildrenOnly);
    for (QWidget *k : kids) {
        k->hide();
        k->setParent(nullptr);
        k->deleteLater();
    }
    delete layout();

    // ---- Rebuild with the new g_theme, then restore ----------------------
    buildUi();

    if (m_tabs) m_tabs->setCurrentIndex(tabIdx);
    m_saveDir->setText(saveDir);
    m_autoCopy->setChecked(autoCopy);
    m_showNotif->setChecked(showNotif);
    m_rememberRegion->setChecked(remember);
    m_themeCombo->blockSignals(true);
    m_themeCombo->setCurrentIndex(themeIdx);
    m_themeCombo->blockSignals(false);

    if (auto *b = m_screenshotFmtGroup->button(fmtId)) b->setChecked(true);
    m_fmtPngBtn->setStyleSheet(cardStyle(m_fmtPngBtn->isChecked()));
    m_fmtJpgBtn->setStyleSheet(cardStyle(m_fmtJpgBtn->isChecked()));
    m_fmtWebpBtn->setStyleSheet(cardStyle(m_fmtWebpBtn->isChecked()));
    m_quality->setValue(quality);
    m_filenamePattern->setText(pattern);

    (recGif ? m_recGifBtn : m_recMp4Btn)->setChecked(true);
    m_recMp4Btn->setStyleSheet(cardStyle(m_recMp4Btn->isChecked()));
    m_recGifBtn->setStyleSheet(cardStyle(m_recGifBtn->isChecked()));
    if (auto *b = m_fpsGroup->button(fpsId)) b->setChecked(true);
    for (QAbstractButton *btn : m_fpsGroup->buttons())
        btn->setStyleSheet(pillStyle(btn->isChecked()));
    if (auto *b = m_recQualGroup->button(recQualId)) b->setChecked(true);
    for (QAbstractButton *btn : m_recQualGroup->buttons())
        btn->setStyleSheet(pillStyle(btn->isChecked()));
    m_showClicks->setChecked(showClicks);

    for (int i = 0; i < m_hotkeyRows.size() && i < shortcuts.size(); ++i) {
        if (m_hotkeyRows[i].shortcut != shortcuts.at(i)) {
            m_hotkeyRows[i].shortcut = shortcuts.at(i);
            refreshBadge(i);
        }
    }

    if (m_logLevelFilter) m_logLevelFilter->setCurrentIndex(logFilter);
    if (m_logSearch) m_logSearch->setText(logSearch);
    if (m_logAutoScroll) m_logAutoScroll->setChecked(logScroll);

    onScreenshotFormatChanged();
    refreshPermissionStatus();
}

// ===========================================================================
// Config load / save
// ===========================================================================

void PreferencesWindow::loadConfig()
{
    QByteArray jsonBytes = sf::configLoadJson();
    if (jsonBytes.isEmpty()) {
        qWarning("Preferences: config load returned nothing; keeping previous values");
        showStatus(QStringLiteral("Failed to load config."), true, 0);
        return;
    }

    QJsonParseError err;
    QJsonDocument doc = QJsonDocument::fromJson(jsonBytes, &err);
    if (doc.isNull() || !doc.isObject()) {
        qWarning("Preferences: config parse error: %s", qPrintable(err.errorString()));
        showStatus(QStringLiteral("Config parse error: ") + err.errorString(), true, 0);
        return;
    }

    QJsonObject obj = doc.object();
    m_savedJson = obj;

    // — General —
    m_saveDir->setText(obj.value(QStringLiteral("save_directory")).toString());
    m_autoCopy->setChecked(obj.value(QStringLiteral("auto_copy_clipboard")).toBool());
    m_showNotif->setChecked(obj.value(QStringLiteral("show_notification")).toBool());
    m_rememberRegion->setChecked(obj.value(QStringLiteral("remember_last_region")).toBool());

    // Remembered region (window-local rect). Persisted so it survives restarts.
    QJsonObject lr = obj.value(QStringLiteral("last_region")).toObject();
    if (!lr.isEmpty()) {
        m_lastRegion = QRect(lr.value(QStringLiteral("x")).toInt(),
                             lr.value(QStringLiteral("y")).toInt(),
                             lr.value(QStringLiteral("w")).toInt(),
                             lr.value(QStringLiteral("h")).toInt());
    }

    // — Theme —
    QString themeName = obj.value(QStringLiteral("theme")).toString(QStringLiteral("Auto"));
    if (m_themeCombo) {
        int themeIdx = 0;
        if (themeName == QStringLiteral("Light")) themeIdx = 1;
        else if (themeName == QStringLiteral("Dark")) themeIdx = 2;
        m_themeCombo->blockSignals(true);
        m_themeCombo->setCurrentIndex(themeIdx);
        m_themeCombo->blockSignals(false);
        applyTheme();
    }

    // — Screenshots format —
    QString fmt = obj.value(QStringLiteral("screenshot_format")).toString();
    if (fmt == QStringLiteral("Jpg") || fmt == QStringLiteral("JPG")) {
        m_fmtJpgBtn->setChecked(true);
    } else if (fmt == QStringLiteral("WebP") || fmt == QStringLiteral("Webp")) {
        m_fmtWebpBtn->setChecked(true);
    } else {
        m_fmtPngBtn->setChecked(true);
    }
    m_fmtPngBtn->setStyleSheet(cardStyle(m_fmtPngBtn->isChecked()));
    m_fmtJpgBtn->setStyleSheet(cardStyle(m_fmtJpgBtn->isChecked()));
    m_fmtWebpBtn->setStyleSheet(cardStyle(m_fmtWebpBtn->isChecked()));

    // — Quality —
    int quality = obj.value(QStringLiteral("jpg_quality")).toInt(90);
    m_quality->setValue(quality);
    m_qualityLabel->setText(QString::number(quality));

    // — Filename pattern —
    m_filenamePattern->setText(obj.value(QStringLiteral("filename_pattern")).toString());

    // — Recording —
    QJsonObject rec = obj.value(QStringLiteral("recording")).toObject();
    QString recFmt = rec.value(QStringLiteral("format")).toString();
    if (recFmt == QStringLiteral("Gif") || recFmt == QStringLiteral("GIF")) {
        m_recGifBtn->setChecked(true);
    } else {
        m_recMp4Btn->setChecked(true);
    }
    m_recMp4Btn->setStyleSheet(cardStyle(m_recMp4Btn->isChecked()));
    m_recGifBtn->setStyleSheet(cardStyle(m_recGifBtn->isChecked()));

    int fps = rec.value(QStringLiteral("fps")).toInt(30);
    QAbstractButton *fpsBtn = m_fpsGroup->button(fps);
    if (fpsBtn) {
        fpsBtn->setChecked(true);
    } else {
        QAbstractButton *fb = m_fpsGroup->button(30);
        if (fb) fb->setChecked(true);
    }
    for (QAbstractButton *btn : m_fpsGroup->buttons())
        btn->setStyleSheet(pillStyle(btn->isChecked()));

    QString qual = rec.value(QStringLiteral("quality")).toString();
    int qualIdx = 1;
    if (qual == QStringLiteral("Low"))  qualIdx = 0;
    else if (qual == QStringLiteral("High")) qualIdx = 2;
    QAbstractButton *qualBtn = m_recQualGroup->button(qualIdx);
    if (qualBtn) qualBtn->setChecked(true);
    for (QAbstractButton *btn : m_recQualGroup->buttons())
        btn->setStyleSheet(pillStyle(btn->isChecked()));

    if (m_showClicks) {
        m_showClicks->setChecked(rec.value(QStringLiteral("show_clicks")).toBool());
    }

    // — Hotkeys —
    // A key missing from the config means "default", not "whatever was in
    // memory before": otherwise an unsaved edit (or a stale value from a
    // previous load) would survive a reload and look persisted.
    QJsonObject hotkeys = obj.value(QStringLiteral("hotkeys")).toObject();
    for (int i = 0; i < m_hotkeyRows.size(); ++i) {
        HotkeyRow &row = m_hotkeyRows[i];
        QJsonObject section = hotkeys.value(row.section).toObject();
        QString shortcut = section.value(row.actionKey).toString();
        if (shortcut.isEmpty() ||
            (row.section == QLatin1String("global") && shortcuts::isAppSettingsChord(shortcut)))
            shortcut = defaultShortcutFor(row.section, row.actionKey);
        if (row.shortcut != shortcut) {
            row.shortcut = shortcut;
            refreshBadge(i);
        }
    }

    onScreenshotFormatChanged();
    m_statusLabel->clear();

    // The getters main.cpp reads come from here, not from the widgets.
    snapshotSavedPrefs();
}

void PreferencesWindow::snapshotSavedPrefs()
{
    m_saved.saveDir          = m_saveDir->text();
    m_saved.autoCopy         = m_autoCopy->isChecked();
    m_saved.showNotif        = m_showNotif->isChecked();
    m_saved.rememberRegion   = m_rememberRegion->isChecked();
    m_saved.screenshotFormat = qMax(0, m_screenshotFmtGroup->checkedId());
    m_saved.jpgQuality       = m_quality->value();
    m_saved.filenamePattern  = m_filenamePattern->text();
    m_saved.showClicks       = m_showClicks && m_showClicks->isChecked();
}

// Parse the on-disk config as an object. Returns false (and leaves *out
// untouched) if it's missing, unparseable, or not an object.
static bool loadConfigObject(QJsonObject *out)
{
    const QByteArray bytes = sf::configLoadJson();
    if (bytes.isEmpty()) return false;
    QJsonParseError err{};
    const QJsonDocument doc = QJsonDocument::fromJson(bytes, &err);
    if (err.error != QJsonParseError::NoError || !doc.isObject()) return false;
    *out = doc.object();
    return true;
}

bool PreferencesWindow::saveConfig()
{
    // Seed from the on-disk config so keys this function doesn't rewrite
    // (last_region, and any Rust-only fields) survive instead of being dropped.
    // The known keys below overwrite their stale values. If the disk read
    // fails, fall back to the last config we successfully loaded/saved rather
    // than an empty object, which would drop every Rust-only field.
    QJsonObject obj;
    if (!loadConfigObject(&obj)) {
        qWarning("Preferences: could not read config before save; "
                 "merging onto the last known-good snapshot");
        obj = m_savedJson;
    }

    // — General —
    obj[QStringLiteral("save_directory")]       = m_saveDir->text();
    obj[QStringLiteral("auto_copy_clipboard")]  = m_autoCopy->isChecked();
    obj[QStringLiteral("show_notification")]    = m_showNotif->isChecked();
    obj[QStringLiteral("remember_last_region")] = m_rememberRegion->isChecked();
    // last_region is carried forward by the seed above; refresh it from the
    // authoritative in-memory value (kept in sync by setLastRegion).
    if (m_lastRegion.isValid()) {
        QJsonObject lr;
        lr[QStringLiteral("x")] = m_lastRegion.x();
        lr[QStringLiteral("y")] = m_lastRegion.y();
        lr[QStringLiteral("w")] = m_lastRegion.width();
        lr[QStringLiteral("h")] = m_lastRegion.height();
        obj[QStringLiteral("last_region")] = lr;
    }

    // — Theme —
    if (m_themeCombo) {
        const QStringList themes = {QStringLiteral("Auto"), QStringLiteral("Light"), QStringLiteral("Dark")};
        obj[QStringLiteral("theme")] = themes.value(m_themeCombo->currentIndex(), QStringLiteral("Auto"));
    }

    // — Screenshots —
    QString fmt = QStringLiteral("Png");
    if (m_fmtJpgBtn->isChecked())       fmt = QStringLiteral("Jpg");
    else if (m_fmtWebpBtn->isChecked()) fmt = QStringLiteral("WebP");
    obj[QStringLiteral("screenshot_format")] = fmt;
    obj[QStringLiteral("jpg_quality")]       = m_quality->value();
    obj[QStringLiteral("filename_pattern")]  = m_filenamePattern->text();

    // — Recording —
    QJsonObject rec;
    rec[QStringLiteral("format")]  = m_recGifBtn->isChecked()
                                         ? QStringLiteral("Gif")
                                         : QStringLiteral("Mp4");
    int fps = 30;
    QAbstractButton *checkedFps = m_fpsGroup->checkedButton();
    if (checkedFps) fps = m_fpsGroup->id(checkedFps);
    rec[QStringLiteral("fps")] = fps;

    QString qualStr = QStringLiteral("Medium");
    int qualId = m_recQualGroup->checkedId();
    if (qualId == 0)      qualStr = QStringLiteral("Low");
    else if (qualId == 2) qualStr = QStringLiteral("High");
    rec[QStringLiteral("quality")] = qualStr;
    rec[QStringLiteral("show_clicks")] = m_showClicks && m_showClicks->isChecked();
    obj[QStringLiteral("recording")] = rec;

    // — Hotkeys —
    QJsonObject hotkeys;
    for (const HotkeyRow &row : m_hotkeyRows) {
        QJsonObject section = hotkeys.value(row.section).toObject();
        section[row.actionKey] = row.shortcut;
        hotkeys[row.section] = section;
    }
    obj[QStringLiteral("hotkeys")] = hotkeys;

    QByteArray jsonBytes = QJsonDocument(obj).toJson(QJsonDocument::Compact);
    bool ok = sf::configSave(jsonBytes);
    if (ok) {
        m_savedJson = obj;
        snapshotSavedPrefs();
        showStatus(QStringLiteral("Saved."), false);
    } else {
        showStatus(QStringLiteral("Error: failed to save config."), true, 0);
    }
    return ok;
}

void PreferencesWindow::setLastRegion(const QRect &region)
{
    if (!region.isValid()) return;
    m_lastRegion = region;

    // Merge-save: load the existing config and overwrite only last_region, so a
    // capture committed while the prefs window has unsaved edits doesn't persist
    // those edits (which a full saveConfig() would).
    //
    // If the on-disk config can't be read, saving `{last_region}` alone would
    // wipe every other setting. Merge onto the last known-good snapshot
    // instead; with no snapshot either, skip persisting (the region still
    // lives in memory for this session).
    QJsonObject obj;
    if (!loadConfigObject(&obj)) {
        if (m_savedJson.isEmpty()) {
            qWarning("Preferences: config unreadable and no snapshot; "
                     "not persisting last region");
            return;
        }
        qWarning("Preferences: config unreadable; persisting last region onto "
                 "the last known-good snapshot");
        obj = m_savedJson;
    }
    QJsonObject lr;
    lr[QStringLiteral("x")] = region.x();
    lr[QStringLiteral("y")] = region.y();
    lr[QStringLiteral("w")] = region.width();
    lr[QStringLiteral("h")] = region.height();
    obj[QStringLiteral("last_region")] = lr;
    if (sf::configSave(QJsonDocument(obj).toJson(QJsonDocument::Compact))) {
        // Keep the snapshot's last_region current, but don't absorb other
        // on-disk keys into it wholesale — only what we wrote.
        if (!m_savedJson.isEmpty())
            m_savedJson[QStringLiteral("last_region")] = lr;
    } else {
        qWarning("Preferences: failed to persist last region");
    }
}

// ===========================================================================
// Logs tab
// ===========================================================================

// QtMsgType is not severity-ordered (QtInfoMsg=4 sorts above QtCriticalMsg=2),
// so map each level to an explicit severity rank before comparing.
static int logSeverityRank(QtMsgType level)
{
    switch (level) {
        case QtDebugMsg:    return 0;
        case QtInfoMsg:     return 1;
        case QtWarningMsg:  return 2;
        case QtCriticalMsg: return 3;
        case QtFatalMsg:    return 4;
    }
    return 0;
}

QWidget *PreferencesWindow::buildLogsTab()
{
    auto *w = new QWidget;
    w->setStyleSheet("QWidget { background: " + g_theme.bg + "; }");
    auto *form = new QVBoxLayout(w);
    form->setContentsMargins(24, 24, 24, 24);
    form->setSpacing(12);

    form->addWidget(makeSectionLabel(QStringLiteral("Application Logs"), w));

    m_logPathLabel = new QLabel(w);
    m_logPathLabel->setTextInteractionFlags(Qt::TextSelectableByMouse);
    m_logPathLabel->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 11px; font-family: 'JetBrains Mono', monospace; background: transparent; }"
    ).arg(g_theme.textMuted));
    m_logPathLabel->setText(QStringLiteral("File: ") + Logger::instance()->filePath());
    form->addWidget(m_logPathLabel);

    // Controls row.
    auto *ctrlRow = new QHBoxLayout;
    ctrlRow->setSpacing(8);

    auto *filterLbl = new QLabel(QStringLiteral("Level:"), w);
    filterLbl->setStyleSheet(QStringLiteral(
        "QLabel { color: %1; font-size: 12px; background: transparent; }"
    ).arg(g_theme.text));
    ctrlRow->addWidget(filterLbl);

    m_logLevelFilter = new QComboBox(w);
    m_logLevelFilter->addItem(QStringLiteral("All"),    -1);
    m_logLevelFilter->addItem(QStringLiteral("Debug+"), logSeverityRank(QtDebugMsg));
    m_logLevelFilter->addItem(QStringLiteral("Info+"),  logSeverityRank(QtInfoMsg));
    m_logLevelFilter->addItem(QStringLiteral("Warn+"),  logSeverityRank(QtWarningMsg));
    m_logLevelFilter->addItem(QStringLiteral("Error"),  logSeverityRank(QtCriticalMsg));
    ctrlRow->addWidget(m_logLevelFilter);
    connect(m_logLevelFilter, QOverload<int>::of(&QComboBox::currentIndexChanged),
            this, [this](int){ reloadLogBuffer(); });

    m_logAutoScroll = new QCheckBox(QStringLiteral("Auto-scroll"), w);
    m_logAutoScroll->setChecked(true);
    m_logAutoScroll->setStyleSheet(QStringLiteral(
        "QCheckBox { color: %1; font-size: 12px; background: transparent; }"
    ).arg(g_theme.text));
    ctrlRow->addWidget(m_logAutoScroll);

    m_logSearch = new QLineEdit(w);
    m_logSearch->setPlaceholderText(QStringLiteral("Filter text…"));
    m_logSearch->setClearButtonEnabled(true);
    m_logSearch->setStyleSheet(QStringLiteral(
        "QLineEdit { background: %1; color: %2; border: 1px solid %3; "
        "border-radius: 6px; padding: 4px 8px; font-size: 12px; min-width: 160px; }"
    ).arg(g_theme.bgInput, g_theme.text, g_theme.border));
    ctrlRow->addWidget(m_logSearch);
    // Debounce: reloadLogBuffer re-renders up to 5000 lines, so doing it per
    // keystroke stalls typing. Parented to m_logSearch so a theme rebuild
    // (which recreates this tab) takes the timer with it.
    m_logSearchDebounce = new QTimer(m_logSearch);
    m_logSearchDebounce->setSingleShot(true);
    m_logSearchDebounce->setInterval(250);
    connect(m_logSearchDebounce, &QTimer::timeout, this, [this]() { reloadLogBuffer(); });
    connect(m_logSearch, &QLineEdit::textChanged, m_logSearchDebounce,
            [this](const QString &) { m_logSearchDebounce->start(); });

    ctrlRow->addStretch();

    auto *copyBtn = new QPushButton(QStringLiteral("Copy"), w);
    copyBtn->setStyleSheet(defaultBtnStyle());
    connect(copyBtn, &QPushButton::clicked, this, [this]() {
        QApplication::clipboard()->setText(m_logView->toPlainText());
        m_statusLabel->setText(QStringLiteral("Logs copied."));
        QTimer::singleShot(2000, this, [this]() { m_statusLabel->clear(); });
    });
    ctrlRow->addWidget(copyBtn);

    auto *revealBtn = new QPushButton(QStringLiteral("Reveal in Finder"), w);
    revealBtn->setStyleSheet(defaultBtnStyle());
    connect(revealBtn, &QPushButton::clicked, this, []() {
        QString path = Logger::instance()->filePath();
        if (QFileInfo::exists(path)) {
            QProcess::startDetached(QStringLiteral("open"),
                {QStringLiteral("-R"), path});
        } else {
            QProcess::startDetached(QStringLiteral("open"),
                {QFileInfo(path).absolutePath()});
        }
    });
    ctrlRow->addWidget(revealBtn);

    auto *saveBtn = new QPushButton(QStringLiteral("Save…"), w);
    saveBtn->setStyleSheet(defaultBtnStyle());
    connect(saveBtn, &QPushButton::clicked, this, [this]() {
        const QString dest = QFileDialog::getSaveFileName(
            this, QStringLiteral("Export Logs"),
            QStringLiteral("snapforge-log.txt"),
            QStringLiteral("Text files (*.txt *.log)"));
        if (dest.isEmpty()) return;
        QFile out(dest);
        if (!out.open(QIODevice::WriteOnly | QIODevice::Text)) {
            m_statusLabel->setText(QStringLiteral("Export failed."));
            return;
        }
        QTextStream ts(&out);
        for (const auto &e : Logger::instance()->recent())
            ts << e.formatted() << '\n';
        m_statusLabel->setText(QStringLiteral("Logs exported."));
        QTimer::singleShot(2000, this, [this]() { m_statusLabel->clear(); });
    });
    ctrlRow->addWidget(saveBtn);

    auto *clearBtn = new QPushButton(QStringLiteral("Clear"), w);
    clearBtn->setStyleSheet(defaultBtnStyle());
    connect(clearBtn, &QPushButton::clicked, this, []() {
        Logger::instance()->clear();
    });
    ctrlRow->addWidget(clearBtn);

    form->addLayout(ctrlRow);

    // The log view.
    m_logView = new QPlainTextEdit(w);
    m_logView->setReadOnly(true);
    m_logView->setMaximumBlockCount(5000);
    m_logView->setStyleSheet(QStringLiteral(
        "QPlainTextEdit { background: %1; color: %2; border: 1px solid %3; "
        "border-radius: 6px; padding: 8px; "
        "font-family: 'JetBrains Mono', 'Menlo', monospace; font-size: 11px; }"
    ).arg(g_theme.bgInput, g_theme.text, g_theme.border));
    form->addWidget(m_logView, 1);

    // Wire Logger signals — append on new entry, reload on clear. Context is
    // m_logView (NOT this): the connection must die with the view when a theme
    // change rebuilds the tabs, or every rebuild would stack another append.
    auto *logger = Logger::instance();
    connect(logger, &Logger::entryAdded, m_logView, [this](const LogEntry &e) {
        const int filter = m_logLevelFilter->currentData().toInt();
        if (filter >= 0 && logSeverityRank(e.level) < filter) return;
        const QString needle = m_logSearch ? m_logSearch->text().trimmed() : QString();
        if (!needle.isEmpty() && !e.formatted().contains(needle, Qt::CaseInsensitive))
            return;
        appendLogLine(e.formatted(), e.level);
    });
    connect(logger, &Logger::cleared, m_logView, [this]() {
        if (m_logView) m_logView->clear();
    });

    reloadLogBuffer();
    return w;
}

// Color per level so errors/warnings jump out while developing.
static QString logLevelColor(QtMsgType level)
{
    switch (level) {
        case QtCriticalMsg:
        case QtFatalMsg:   return QStringLiteral("#ff6b6b"); // red
        case QtWarningMsg: return QStringLiteral("#ffb454"); // amber
        case QtInfoMsg:    return QStringLiteral("#6ab0f3"); // blue
        case QtDebugMsg:   return g_theme.textMuted;          // dim
    }
    return g_theme.text;
}

void PreferencesWindow::appendLogLine(const QString &line, QtMsgType level)
{
    if (!m_logView) return;
    m_logView->appendHtml(QStringLiteral("<span style=\"color:%1;\">%2</span>")
                              .arg(logLevelColor(level), line.toHtmlEscaped()));
    if (m_logAutoScroll && m_logAutoScroll->isChecked()) {
        auto *bar = m_logView->verticalScrollBar();
        bar->setValue(bar->maximum());
    }
}

void PreferencesWindow::reloadLogBuffer()
{
    if (!m_logView) return;
    m_logView->clear();
    const int filter = m_logLevelFilter ? m_logLevelFilter->currentData().toInt() : -1;
    const QString needle = m_logSearch ? m_logSearch->text().trimmed() : QString();
    for (const auto &e : Logger::instance()->recent()) {
        if (filter >= 0 && logSeverityRank(e.level) < filter) continue;
        if (!needle.isEmpty() && !e.formatted().contains(needle, Qt::CaseInsensitive))
            continue;
        appendLogLine(e.formatted(), e.level);
    }
}

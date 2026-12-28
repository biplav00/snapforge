#include "HistoryWindow.h"
#include "RevealInFinder.h"
#include "SnapforgeClient.h"

#include <QApplication>
#include <QClipboard>
#include <QFileInfo>
#include <QFutureWatcher>
#include <QHBoxLayout>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QMessageBox>
#include <QPixmap>
#include <QPointer>
#include <QPushButton>
#include <QResizeEvent>
#include <QScrollArea>
#include <QShowEvent>
#include <QTimer>
#include <QVBoxLayout>
#include <QtConcurrent/QtConcurrent>
#include <algorithm>

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

static bool extensionIsImage(const QString &ext) {
    static const QStringList imgs = {"png", "jpg", "jpeg", "webp"};
    return imgs.contains(ext.toLower());
}

static bool extensionIsVideo(const QString &ext) {
    // GIF recordings are listed with videos (the recorder produces them); they
    // get no "Copy image" button, matching the other recordings.
    static const QStringList vids = {"mp4", "mov", "m4v", "webm", "gif"};
    return vids.contains(ext.toLower());
}

// ---------------------------------------------------------------------------
// HistoryCard
// ---------------------------------------------------------------------------

HistoryCard::HistoryCard(const HistoryEntry &entry, QWidget *parent)
    : QFrame(parent)
    , m_path(entry.path)
    , m_timestamp(entry.timestamp)
    , m_thumbPath(entry.thumbnailPath)
{
    setFrameShape(QFrame::NoFrame);
    setFixedWidth(220);
    setStyleSheet(
        "HistoryCard { background: #191d26; border: 1px solid #262d3d; border-radius: 12px; }"
    );

    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(8, 8, 8, 8);
    root->setSpacing(6);

    // --- Thumbnail ---
    // Thumbnail is decoded asynchronously by HistoryWindow (setThumbnail).
    auto *thumbLabel = new QLabel(this);
    m_thumbLabel = thumbLabel;
    thumbLabel->setFixedHeight(130);
    thumbLabel->setAlignment(Qt::AlignCenter);
    thumbLabel->setScaledContents(false);
    thumbLabel->setStyleSheet("QLabel { background: #1e2330; border-radius: 8px; }");
    if (m_thumbPath.isEmpty())
        thumbLabel->setText(isVideo() ? "[video]" : "[no preview]");
    else
        thumbLabel->setText(QStringLiteral("…"));
    root->addWidget(thumbLabel);

    // --- Filename ---
    QString name = QFileInfo(m_path).fileName();
    auto *nameLabel = new QLabel(name, this);
    nameLabel->setWordWrap(false);
    nameLabel->setToolTip(m_path);
    nameLabel->setStyleSheet("QLabel { color: #e8ecf4; font-family: 'JetBrains Mono', monospace; font-size: 11px; background: transparent; }");
    {
        QFont f = nameLabel->font();
        f.setPointSize(10);
        nameLabel->setFont(f);
    }
    nameLabel->setMaximumWidth(204);
    root->addWidget(nameLabel);

    // --- Timestamp ---
    if (!m_timestamp.isEmpty()) {
        auto *tsLabel = new QLabel(m_timestamp, this);
        {
            QFont f = tsLabel->font();
            f.setPointSize(9);
            tsLabel->setFont(f);
        }
        tsLabel->setStyleSheet("QLabel { color: #3d4660; font-family: 'JetBrains Mono', monospace; background: transparent; }");
        root->addWidget(tsLabel);
    }

    // --- Action buttons ---
    auto *btnRow = new QHBoxLayout();
    btnRow->setSpacing(4);

    QString actionBtnStyle =
        "QPushButton { background: #1e2330; color: #8b95ab; border: 1px solid #262d3d;"
        "  border-radius: 4px; padding: 4px 10px; font-size: 11px;"
        "  font-family: 'JetBrains Mono', monospace; }"
        "QPushButton:hover { background: #1c2130; color: #e8ecf4; border-color: #3a4460; }";

    auto *showBtn = new QPushButton("Show", this);
    showBtn->setToolTip("Show in Folder");
    showBtn->setFixedHeight(24);
    showBtn->setStyleSheet(actionBtnStyle);
    connect(showBtn, &QPushButton::clicked, this, [this]() {
        emit showInFolderRequested(m_path);
    });
    btnRow->addWidget(showBtn);

    if (isImage()) {
        auto *copyBtn = new QPushButton("Copy", this);
        copyBtn->setFixedHeight(24);
        copyBtn->setStyleSheet(actionBtnStyle);
        connect(copyBtn, &QPushButton::clicked, this, [this]() {
            emit copyRequested(m_path);
        });
        btnRow->addWidget(copyBtn);
    }

    auto *delBtn = new QPushButton("Remove", this);
    // Only drops the history entry; the file on disk is left alone.
    delBtn->setToolTip("Remove from history (the file is not deleted)");
    delBtn->setFixedHeight(24);
    delBtn->setStyleSheet(
        "QPushButton { background: #1e2330; color: #ef4444; border: 1px solid rgba(239,68,68,0.2);"
        "  border-radius: 4px; padding: 4px 10px; font-size: 11px;"
        "  font-family: 'JetBrains Mono', monospace; }"
        "QPushButton:hover { background: rgba(239,68,68,0.15); color: white; border-color: rgba(239,68,68,0.4); }"
    );
    connect(delBtn, &QPushButton::clicked, this, [this]() {
        emit deleteRequested(m_path);
    });
    btnRow->addWidget(delBtn);

    root->addLayout(btnRow);
}

void HistoryCard::setThumbnail(const QImage &img) {
    if (!m_thumbLabel) return;
    if (img.isNull()) {
        m_thumbLabel->setText(isVideo() ? "[video]" : "[no preview]");
        return;
    }
    m_thumbLabel->setPixmap(QPixmap::fromImage(img)); // carries its devicePixelRatio
}

bool HistoryCard::isImage() const {
    return extensionIsImage(QFileInfo(m_path).suffix());
}

bool HistoryCard::isVideo() const {
    return extensionIsVideo(QFileInfo(m_path).suffix());
}

// ---------------------------------------------------------------------------
// HistoryWindow
// ---------------------------------------------------------------------------

HistoryWindow::HistoryWindow(QWidget *parent)
    : QWidget(parent)
{
    setWindowTitle("Snapforge History");
    resize(960, 640);
    setMinimumSize(600, 400);

    setStyleSheet(
        "HistoryWindow { background: #0c0e12; color: #e8ecf4; }"
        "QWidget { background: #0c0e12; color: #e8ecf4; font-family: 'DM Sans', -apple-system, sans-serif; font-size: 13px; }"
    );

    setupUi();

    m_refreshTimer = new QTimer(this);
    m_refreshTimer->setSingleShot(true);
    m_refreshTimer->setInterval(0);
    connect(m_refreshTimer, &QTimer::timeout, this, &HistoryWindow::doRefreshHistory);

    // Search filters on every keystroke otherwise, rebuilding all cards.
    m_searchDebounce = new QTimer(this);
    m_searchDebounce->setSingleShot(true);
    m_searchDebounce->setInterval(250);
    connect(m_searchDebounce, &QTimer::timeout, this, &HistoryWindow::applyFilters);
}

void HistoryWindow::setupUi() {
    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(12, 12, 12, 12);
    root->setSpacing(8);

    // --- Toolbar ---
    auto *toolbar = new QHBoxLayout();
    toolbar->setSpacing(8);

    m_searchEdit = new QLineEdit(this);
    m_searchEdit->setPlaceholderText("Search...");
    m_searchEdit->setMinimumWidth(180);
    m_searchEdit->setStyleSheet(
        "QLineEdit { background: #151920; border: 1px solid #262d3d; border-radius: 8px;"
        "  padding: 8px 12px; color: #e8ecf4; font-family: 'JetBrains Mono', monospace; font-size: 12px; }"
        "QLineEdit:focus { border-color: #3b82f6; }"
        "QLineEdit::placeholder { color: #3d4660; }"
    );
    connect(m_searchEdit, &QLineEdit::textChanged, this, &HistoryWindow::onSearchChanged);
    toolbar->addWidget(m_searchEdit);

    QString comboStyle =
        "QComboBox { background: #151920; border: 1px solid #262d3d; border-radius: 20px;"
        "  padding: 6px 14px; color: #8b95ab; font-family: 'JetBrains Mono', monospace; font-size: 11px; }"
        "QComboBox:hover { border-color: #3a4460; color: #e8ecf4; }"
        "QComboBox::drop-down { border: none; }"
        "QComboBox QAbstractItemView { background: #191d26; border: 1px solid #262d3d;"
        "  color: #e8ecf4; selection-background-color: #1a2540; }";

    m_filterCombo = new QComboBox(this);
    m_filterCombo->addItems({"All", "Images", "Videos"});
    m_filterCombo->setStyleSheet(comboStyle);
    connect(m_filterCombo, QOverload<int>::of(&QComboBox::currentIndexChanged),
            this, &HistoryWindow::onFilterChanged);
    toolbar->addWidget(m_filterCombo);

    m_sortCombo = new QComboBox(this);
    m_sortCombo->addItems({"Newest", "Oldest", "Name"});
    m_sortCombo->setStyleSheet(comboStyle);
    connect(m_sortCombo, QOverload<int>::of(&QComboBox::currentIndexChanged),
            this, &HistoryWindow::onSortChanged);
    toolbar->addWidget(m_sortCombo);

    toolbar->addStretch();
    root->addLayout(toolbar);

    // --- Separator ---
    auto *sep = new QFrame(this);
    sep->setFrameShape(QFrame::HLine);
    sep->setFrameShadow(QFrame::Sunken);
    sep->setStyleSheet("QFrame { background: #1e2330; border: none; max-height: 1px; }");
    root->addWidget(sep);

    // --- Scroll area with grid ---
    m_scrollArea = new QScrollArea(this);
    m_scrollArea->setWidgetResizable(true);
    m_scrollArea->setHorizontalScrollBarPolicy(Qt::ScrollBarAsNeeded);
    m_scrollArea->setVerticalScrollBarPolicy(Qt::ScrollBarAsNeeded);
    m_scrollArea->setStyleSheet(
        "QScrollArea { background: #0c0e12; border: none; }"
        "QScrollBar:vertical { background: #13161c; width: 8px; }"
        "QScrollBar::handle:vertical { background: #3a4460; border-radius: 4px; min-height: 20px; }"
        "QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }"
    );

    m_gridWidget = new QWidget();
    m_gridWidget->setStyleSheet("QWidget { background: #0c0e12; }");
    m_gridLayout = new QGridLayout(m_gridWidget);
    m_gridLayout->setSpacing(12);
    m_gridLayout->setContentsMargins(8, 8, 8, 8);
    m_gridLayout->setAlignment(Qt::AlignTop | Qt::AlignLeft);

    m_scrollArea->setWidget(m_gridWidget);
    root->addWidget(m_scrollArea, 1);

    // --- Footer ---
    auto *footer = new QHBoxLayout();
    footer->setSpacing(8);

    m_countLabel = new QLabel("0 items", this);
    m_countLabel->setStyleSheet("QLabel { color: #3d4660; font-family: 'JetBrains Mono', monospace; font-size: 11px; background: transparent; }");
    footer->addWidget(m_countLabel);
    footer->addStretch();

    m_clearAllBtn = new QPushButton("Clear All", this);
    m_clearAllBtn->setStyleSheet(
        "QPushButton { background: transparent; color: #ef4444; border: 1px solid rgba(239,68,68,0.2);"
        "  border-radius: 5px; padding: 5px 14px; font-family: 'JetBrains Mono', monospace; font-size: 11px; }"
        "QPushButton:hover { background: rgba(239,68,68,0.15); border-color: rgba(239,68,68,0.4); }"
    );
    connect(m_clearAllBtn, &QPushButton::clicked, this, &HistoryWindow::onClearAll);
    footer->addWidget(m_clearAllBtn);

    root->addLayout(footer);
}

void HistoryWindow::showEvent(QShowEvent *event) {
    QWidget::showEvent(event);
    refreshHistory();
}

void HistoryWindow::refreshHistory() {
    m_refreshTimer->start();
}

void HistoryWindow::doRefreshHistory() {
    QByteArray raw = sf::historyListJson();
    if (raw.isEmpty()) {
        m_allEntries.clear();
        loadEntries({});
        return;
    }
    QString json = QString::fromUtf8(raw);

    QList<HistoryEntry> entries = parseJson(json);
    m_allEntries = entries;
    applyFilters();
}

QList<HistoryEntry> HistoryWindow::parseJson(const QString &json) const {
    QList<HistoryEntry> result;
    QJsonDocument doc = QJsonDocument::fromJson(json.toUtf8());
    if (!doc.isArray()) return result;

    const QJsonArray arr = doc.array();
    for (const QJsonValue &val : arr) {
        if (!val.isObject()) continue;
        QJsonObject obj = val.toObject();
        HistoryEntry e;
        e.path          = obj.value("path").toString();
        e.timestamp     = obj.value("timestamp").toString();
        e.thumbnailPath = obj.value("thumbnail_path").toString();
        if (!e.path.isEmpty()) {
            result.append(e);
        }
    }
    return result;
}

QList<HistoryEntry> HistoryWindow::sortedEntries(QList<HistoryEntry> entries) const {
    int sortIdx = m_sortCombo ? m_sortCombo->currentIndex() : 0;

    if (sortIdx == 0) {
        // Newest first — sort by timestamp descending
        std::stable_sort(entries.begin(), entries.end(), [](const HistoryEntry &a, const HistoryEntry &b) {
            return a.timestamp > b.timestamp;
        });
    } else if (sortIdx == 1) {
        // Oldest first
        std::stable_sort(entries.begin(), entries.end(), [](const HistoryEntry &a, const HistoryEntry &b) {
            return a.timestamp < b.timestamp;
        });
    } else {
        // By name
        std::stable_sort(entries.begin(), entries.end(), [](const HistoryEntry &a, const HistoryEntry &b) {
            return QFileInfo(a.path).fileName().toLower() < QFileInfo(b.path).fileName().toLower();
        });
    }
    return entries;
}

void HistoryWindow::applyFilters() {
    const QString search    = m_searchEdit   ? m_searchEdit->text().toLower()   : QString();
    const int     filterIdx = m_filterCombo  ? m_filterCombo->currentIndex()    : 0;

    QList<HistoryEntry> filtered;
    for (const HistoryEntry &e : m_allEntries) {
        // Search filter
        if (!search.isEmpty()) {
            QString fname = QFileInfo(e.path).fileName().toLower();
            if (!fname.contains(search)) continue;
        }

        // Type filter
        QString ext = QFileInfo(e.path).suffix();
        if (filterIdx == 1 && !extensionIsImage(ext)) continue;
        if (filterIdx == 2 && !extensionIsVideo(ext)) continue;

        filtered.append(e);
    }

    loadEntries(sortedEntries(filtered));
}

void HistoryWindow::loadEntries(const QList<HistoryEntry> &entries) {
    // Remove old cards
    for (HistoryCard *c : m_cards) {
        m_gridLayout->removeWidget(c);
        c->deleteLater();
    }
    m_cards.clear();

    for (const HistoryEntry &e : entries) {
        auto *card = new HistoryCard(e, m_gridWidget);
        connect(card, &HistoryCard::deleteRequested,      this, &HistoryWindow::onDeleteEntry);
        connect(card, &HistoryCard::showInFolderRequested, this, &HistoryWindow::onShowInFolder);
        connect(card, &HistoryCard::copyRequested,        this, &HistoryWindow::onCopyEntry);
        m_cards.append(card);
        requestThumbnail(card);
    }

    m_colCount = -1; // force placement even if the width didn't change
    reflowCards();

    updateFooter();
}

void HistoryWindow::reflowCards() {
    // Each card is ~200px wide + 12px spacing; the scroll area handles overflow.
    const int colCount = qMax(1, (m_scrollArea->viewport()->width() - 8) / (200 + 12));
    if (colCount == m_colCount) return;
    m_colCount = colCount;

    // Clear the previous stretch row: a stale stretch landing between rows of
    // the new, taller layout would open a gap mid-grid.
    m_gridLayout->setRowStretch(m_stretchRow, 0);

    int row = 0, col = 0;
    for (HistoryCard *card : m_cards) {
        m_gridLayout->removeWidget(card);
        m_gridLayout->addWidget(card, row, col, Qt::AlignTop | Qt::AlignLeft);
        col++;
        if (col >= colCount) {
            col = 0;
            row++;
        }
    }

    // Stretch spacer after the last row to push cards to top-left.
    m_stretchRow = row + 1;
    m_gridLayout->setRowStretch(m_stretchRow, 1);
}

void HistoryWindow::updateFooter() {
    if (m_countLabel) {
        int n = m_cards.size();
        m_countLabel->setText(QString("%1 item%2").arg(n).arg(n == 1 ? "" : "s"));
    }
}

// --- Slots ---

void HistoryWindow::onSearchChanged(const QString &) {
    m_searchDebounce->start();
}

void HistoryWindow::requestThumbnail(HistoryCard *card) {
    const QString path = card->thumbnailPath();
    if (path.isEmpty()) return;
    const double dpr = devicePixelRatioF() > 0 ? devicePixelRatioF() : 1.0;
    const QString key = path + QLatin1Char('@') + QString::number(dpr);
    auto hit = m_thumbCache.constFind(key);
    if (hit != m_thumbCache.constEnd()) {
        card->setThumbnail(hit.value());
        return;
    }
    if (m_thumbPending.contains(key)) return; // card gets filled on completion
    m_thumbPending.insert(key);

    auto *watcher = new QFutureWatcher<QImage>(this);
    QPointer<HistoryWindow> guard(this);
    connect(watcher, &QFutureWatcher<QImage>::finished, this, [this, guard, watcher, key, path]() {
        if (!guard) return; // watcher died with us
        const QImage img = watcher->result();
        watcher->deleteLater();
        m_thumbPending.remove(key);
        m_thumbCache.insert(key, img);
        // Cards may have been rebuilt (search/filter) since the request —
        // fill whichever current cards show this file.
        for (HistoryCard *c : m_cards) {
            if (c && c->thumbnailPath() == path) c->setThumbnail(img);
        }
    });
    // QImage (not QPixmap) is safe off the GUI thread. Scale to device pixels
    // so the thumbnail is sharp on Retina.
    watcher->setFuture(QtConcurrent::run([path, dpr]() -> QImage {
        QImage img(path);
        if (img.isNull()) return QImage();
        QImage scaled = img.scaled(QSize(qRound(184 * dpr), qRound(120 * dpr)),
                                   Qt::KeepAspectRatio, Qt::SmoothTransformation);
        scaled.setDevicePixelRatio(dpr);
        return scaled;
    }));
}

void HistoryWindow::flashStatus(const QString &text) {
    if (!m_countLabel) return;
    m_countLabel->setText(text);
    QPointer<HistoryWindow> guard(this);
    QTimer::singleShot(3000, this, [guard]() { if (guard) guard->updateFooter(); });
}

void HistoryWindow::onFilterChanged(int) {
    applyFilters();
}

void HistoryWindow::onSortChanged(int) {
    applyFilters();
}

void HistoryWindow::onClearAll() {
    if (m_allEntries.isEmpty()) return;

    QMessageBox::StandardButton btn = QMessageBox::question(
        this, "Clear History",
        "Remove all history entries? Files will not be deleted from disk.",
        QMessageBox::Yes | QMessageBox::Cancel, QMessageBox::Cancel);

    if (btn != QMessageBox::Yes) return;

    if (!sf::historyClear()) {
        qWarning("History: clear failed: %s", qUtf8Printable(sf::lastError()));
        flashStatus(QStringLiteral("Could not clear history."));
        return;
    }
    m_allEntries.clear();
    loadEntries({});
}

void HistoryWindow::onDeleteEntry(const QString &path) {
    // Only drop the card if the index really forgot the entry; otherwise it
    // would silently reappear on the next refresh.
    if (!sf::historyDelete(path)) {
        qWarning("History: remove failed for %s: %s", qUtf8Printable(path),
                 qUtf8Printable(sf::lastError()));
        flashStatus(QStringLiteral("Could not remove entry from history."));
        return;
    }

    // Remove from master list
    m_allEntries.erase(
        std::remove_if(m_allEntries.begin(), m_allEntries.end(),
                       [&path](const HistoryEntry &e) { return e.path == path; }),
        m_allEntries.end());

    applyFilters();
}

void HistoryWindow::onShowInFolder(const QString &path) {
    revealInFinder(path);
}

void HistoryWindow::resizeEvent(QResizeEvent *event) {
    QWidget::resizeEvent(event);
    // L5: re-flow the card grid when the window is resized. Only moves the
    // existing cards into the new column count — rebuilding them here (the
    // old applyFilters() call) reloaded every thumbnail from disk on each
    // resize tick.
    reflowCards();
}

void HistoryWindow::onCopyEntry(const QString &path) {
    // M10: load the image off the UI thread (it can be several MB) and only
    // touch the clipboard once the decoded RGBA pixels are ready.
    //
    // Fix #13: the watcher is parented to `this` so it dies with the window,
    // and we capture a QPointer guard so the continuation no-ops rather than
    // touching a freed `this` if the window closed mid-decode.
    auto *watcher = new QFutureWatcher<QImage>(this);
    QPointer<HistoryWindow> guard(this);
    connect(watcher, &QFutureWatcher<QImage>::finished, this, [watcher, guard]() {
        if (!guard) {
            // Parent (this) was destroyed, which means Qt has already
            // scheduled the watcher for deletion as a child. Calling
            // deleteLater() here would be a double-delete. Just bail.
            return;
        }
        QImage rgba = watcher->result();
        if (rgba.isNull()) {
            qWarning("History clipboard copy failed: could not read the image");
            guard->flashStatus(QStringLiteral("Could not copy: the image can't be read."));
        } else {
            // Clipboard-only use case: leave outputPath empty.
            sf::SaveReq req;
            req.copyToClipboard = true;
            if (!sf::savePrerendered(rgba.constBits(),
                                     static_cast<size_t>(rgba.sizeInBytes()),
                                     static_cast<uint32_t>(rgba.width()),
                                     static_cast<uint32_t>(rgba.height()),
                                     req)) {
                qWarning("History clipboard copy failed: %s", qUtf8Printable(sf::lastError()));
                guard->flashStatus(QStringLiteral("Could not copy to the clipboard."));
            }
        }
        watcher->deleteLater();
    });
    watcher->setFuture(QtConcurrent::run([path]() -> QImage {
        QImage img(path);
        if (img.isNull()) return QImage();
        return img.convertToFormat(QImage::Format_RGBA8888);
    }));
}

#include <QtTest/QtTest>

#include "ScreenshotFilename.h"

class TestFilename : public QObject {
    Q_OBJECT
private slots:
    void build_data() {
        QTest::addColumn<QString>("pattern");
        QTest::addColumn<QString>("expected");
        QTest::newRow("empty") << "" << "screenshot_2026-01-02_03-04-05.jpg";
        QTest::newRow("tokens") << "s-{date}-{time}" << "s-2026-01-02-03-04-05.jpg";
        QTest::newRow("datetime") << "{datetime}" << "2026-01-02_03-04-05.jpg";
        QTest::newRow("dot in name") << "v1.2 {date}" << "v1.2 2026-01-02.jpg";
        QTest::newRow("dot before end") << "app v1.2" << "app v1.2.jpg";
        QTest::newRow("other format") << "shot.PNG" << "shot.jpg";
        QTest::newRow("jpeg") << "shot.jpeg" << "shot.jpg";
        QTest::newRow("same format") << "shot.jpg" << "shot.jpg";
        QTest::newRow("only an extension") << ".png" << ".png.jpg";
    }
    void build() {
        QFETCH(QString, pattern);
        QFETCH(QString, expected);
        const QDateTime now(QDate(2026, 1, 2), QTime(3, 4, 5));
        QCOMPARE(buildScreenshotFilename(pattern, "jpg", now), expected);
    }
};

QTEST_GUILESS_MAIN(TestFilename)
#include "tst_filename.moc"

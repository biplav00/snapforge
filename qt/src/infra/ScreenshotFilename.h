#pragma once

#include <QDateTime>
#include <QRegularExpression>
#include <QString>

// Expands {date}, {time} and {datetime} in `pattern` and makes the name end in
// `ext`. Only a known image extension is replaced: any other dot ("v1.2") is
// part of the name.
inline QString buildScreenshotFilename(const QString &pattern, const QString &ext,
                                       const QDateTime &now) {
    const QString timestamp = now.toString("yyyy-MM-dd_HH-mm-ss");
    if (pattern.isEmpty())
        return QStringLiteral("screenshot_%1.%2").arg(timestamp, ext);

    QString name = pattern;
    name.replace("{date}", now.toString("yyyy-MM-dd"));
    name.replace("{time}", now.toString("HH-mm-ss"));
    name.replace("{datetime}", timestamp);

    static const QRegularExpression imageExt(
        QStringLiteral("(?<=.)\\.(png|jpe?g|webp)$"),
        QRegularExpression::CaseInsensitiveOption);
    name.remove(imageExt);
    return name + "." + ext;
}

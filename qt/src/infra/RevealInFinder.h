#pragma once

#include <QFileInfo>
#include <QProcess>
#include <QString>

// Selects `path` in Finder, or opens its folder when the file is gone.
inline void revealInFinder(const QString &path) {
    const QFileInfo fi(path);
    QProcess::startDetached(QStringLiteral("open"),
                            fi.exists() ? QStringList{QStringLiteral("-R"), path}
                                        : QStringList{fi.absolutePath()});
}

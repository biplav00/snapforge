#pragma once

#include <QObject>
#include <QString>

class RecordingManager;
class TrayIcon;

// Wires RecordingManager's lifecycle signals (started/stopped/paused/resumed/
// error) to the user-visible feedback they trigger:
//   * stop-button state + recording-menu swap (TrayIcon)
//   * Input Monitoring check when clicks should be shown
//   * clipboard copy of the finished file URL (if "Auto copy" is on)
//   * history.add (currently implicit via the recording pipeline)
//   * deferred QMessageBox modal on error
//
// Construct after all collaborators exist; the controller installs its
// connections in its constructor. Lifetime is bound to its QObject parent.
class RecordingController : public QObject {
    Q_OBJECT
public:
    RecordingController(RecordingManager  *recording,
                        TrayIcon          *tray,
                        QObject           *parent = nullptr);

private:
    RecordingManager  *m_recording = nullptr;
    TrayIcon          *m_tray      = nullptr;

    void onStarted(const QString &path);
    void onStopped(const QString &path);
    void onPaused();
    void onResumed();
    void onError(const QString &message);
    void onWarning(const QString &message);
};

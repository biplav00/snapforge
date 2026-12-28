// In-memory SnapforgeClient fake. Linked into test targets INSTEAD of
// SnapforgeClient.cpp (and instead of libsnapforge_ffi.a), so a unit under
// test exercises no real FFI, no display, and no TCC grant. Behaviour is
// driven through sf::test::state() (see SnapforgeClientTesting.h).

#include "SnapforgeClient.h"
#include "SnapforgeClientTesting.h"

namespace sf {
namespace {
int kRecToken = 0; // non-null sentinel so handle.valid() is true
} // namespace

QString lastError() { return test::state().lastError; }

std::optional<QImage> captureFullscreen(uint32_t) {
    QImage img(2, 2, QImage::Format_RGBA8888);
    img.fill(Qt::red);
    return img;
}

bool hasPermission() { return test::state().hasPermission; }
bool requestPermission() { return test::state().requestPermissionResult; }
bool requestClickPermission() { return true; }
int displayAtPoint(int32_t, int32_t) { return 0; }
double displayScaleFactor() { return 2.0; }
QString defaultSavePath() { return QStringLiteral("/fake/Snapforge"); }

QByteArray historyListJson() {
    return QByteArrayLiteral("[]");
}
bool historyDelete(const QString &) { return true; }
bool historyClear() { return true; }
bool isIncompleteMp4(const QString &) { return false; }

QByteArray configLoadJson() { return test::state().configJson; }
bool configSave(const QByteArray &json) {
    test::state().savedConfigJson = json;
    return test::state().configSaveSucceeds;
}

std::optional<SaveResult> savePrerendered(const uint8_t *, std::size_t, uint32_t,
                                          uint32_t, const SaveReq &) {
    return SaveResult{};
}

RecHandle recordStart(const RecordReq &req) {
    test::state().lastRecordReq = req;
    return test::state().recordStartSucceeds ? RecHandle{&kRecToken} : RecHandle{};
}
bool recordStop(RecHandle handle) {
    auto &st = test::state();
    ++st.recordStopCalls;
    // Optional blocking hook so tests can hold the stop worker mid-finalize.
    // Runs on the stop worker thread.
    // Copy first: a test may reassign the hook while a worker is parked in it.
    if (auto hook = st.recordStopHook) hook();
    if (!handle.valid()) return false;
    if (!st.recordStopSucceeds) {
        st.lastError = st.recordStopError;
        return false;
    }
    return true;
}
bool recordPause(RecHandle handle) {
    return handle.valid() && test::state().recordPauseSucceeds;
}
bool recordResume(RecHandle handle) {
    return handle.valid() && test::state().recordResumeSucceeds;
}
void recordFreeHandle(RecHandle) {}
QString recordOutputPath(RecHandle handle) {
    if (!handle.valid()) return QString();
    const auto &st = test::state();
    if (st.recordOutputPathOverride) return *st.recordOutputPathOverride;
    return st.lastRecordReq ? st.lastRecordReq->outputPath : QString();
}
int recordIsAlive(RecHandle handle) {
    if (!handle.valid()) return -1;
    return test::state().recordAlive ? 1 : 0;
}

void setLogCallback(LogCallback) {}

namespace test {

State &state() {
    static State s;
    return s;
}

void reset() { state() = State{}; }

} // namespace test
} // namespace sf

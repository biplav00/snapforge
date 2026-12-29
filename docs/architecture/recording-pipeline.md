# Recording pipeline

From the use-case call to the file on disk.

## Sequence

`snapforge_core::recording::start_recording(RecordingRequest)` starts the encoder, which finds ffmpeg, spawns it and starts a worker thread that writes frames to its stdin. It returns a `RecordingHandle`. `stop_recording(handle)` closes stdin, waits for ffmpeg and, if the request asked for it, adds the file to history (incomplete MP4s are skipped).

## ffmpeg invocation

Built in `crates/encode/src/record/ffmpeg.rs` (`ffmpeg_args`). Shape for MP4:

```
ffmpeg -y -nostats -loglevel error \
       -f rawvideo -pix_fmt {bgra|rgba} -s WxH -r FPS -i - -an \
       -c:v libx264 -preset fast -crf {28|23|18} \
       -vf scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=...bt709... \
       -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv \
       -g {2*FPS} -movflags +frag_keyframe+empty_moov+default_base_moof \
       -- {output_path}
```

- **Pixels in**: `bgra` on macOS, `rgba` on Windows, because that is what each system's frame source delivers.
- **Size**: the output is at most 1920 px on the long side. On macOS the frames already arrive that small. On Windows they arrive at full size, and the `scale` filter (`scale=W:H:...`, or `scale=W:H,` before the GIF palette) shrinks larger ones. Smaller ones are never scaled.
- **Colour**: captured pixels are sRGB (see [Frame source](#frame-source-capturerecordingsource)). RGB→YUV uses the BT.709 matrix (ffmpeg's default is BT.601), and the stream is tagged BT.709/limited range so players decode it correctly. BT.709 primaries are the same as sRGB's, so colours are not shifted.
- **Fragmented MP4**: `empty_moov` + `frag_keyframe` with a keyframe every 2 s means a recording interrupted by a crash or kill is still playable up to the last completed fragment. The file still begins with `ftyp` followed by an (empty) `moov`, so `is_incomplete_mp4` treats such files as complete.
- **GIF** uses a streaming per-frame palette (`palettegen=stats_mode=single` / `paletteuse=new=1`) and no colour tags.

The ffmpeg binary is located (`find_ffmpeg`: the path in the request, then next to the app, then on `PATH`) and validated (`ffmpeg -version`) once; the successful result is cached for later recordings, so these subprocesses don't run on the caller's thread every time. On Windows, `PATH` is searched in the code rather than with `where`, because `where` also looks in the current folder, where anyone could have put an `ffmpeg.exe`. Every ffmpeg process there is started with `CREATE_NO_WINDOW`, so no console window flashes up.

One worker (`start_worker`) serves both systems. `display_info` reads the display's size, origin and scale from the system, `plan_capture` turns them and the region into the frame size and the click mapping, and each system has its own `RecordingSource`. Only the region is captured, so an 800x240 region gives an 800x240 video. On macOS, ScreenCaptureKit delivers sRGB BGRA, shrunk to at most 1920 px on the long side if the area is larger. Frames are written to ffmpeg's stdin at a constant frame rate. If the loop stalls, the missed slots are filled with copies of the *previous* frame before the new frame is written, so new content never appears early. The requested region is in physical pixels of the display. It is clipped to the display bounds and rounded to even numbers; a region entirely off-screen or too small fails the start with `CaptureFailed`.

### Frame source on macOS (`capture::RecordingSource`)

The worker creates a `RecordingSource` (in `crates/capture/src/capture/macos.rs`) on its own thread:

- **Normal path: `StreamCapture`** (`capture/macos/stream.rs`). It runs one `SCStream` over the display (`SCContentFilter initWithDisplay:excludingWindows:@[]`, the same content as screenshots). For a region, `sourceRect` limits it to that part, given in points (physical pixels divided by the display's scale); for a whole display it is not set. It is configured with width and height equal to the output size, `kCVPixelFormatType_32BGRA`, `colorSpaceName = kCGColorSpaceSRGB`, `minimumFrameInterval = 1/fps`, `queueDepth = 4` and the cursor shown. SCK pushes `CMSampleBuffer`s to an `SCStreamOutput` object on a private serial dispatch queue. Only `SCFrameStatus.Complete` buffers are used. Idle buffers (screen unchanged) carry no image and are skipped. The `CVPixelBuffer` is locked read-only, copied row by row (it honours `bytesPerRow` padding) into a one-frame mailbox (`FrameSlot`, which recycles buffers), and unlocked. Each output slot, the encode loop takes the newest frame, if one arrived since the last slot. When none has arrived, it repeats the previous frame, which counts as a success. Pacing (`FrameClock`), pause and click compositing do not depend on the source. The worker waits up to 2 s for the first frame. If none arrives, the file starts with a black frame and a warning is logged.
- **Stream failure**: `SCStreamDelegate stream:didStopWithError:` marks the stream dead. Every poll after that fails with `CaptureFailed`, so the usual 3 s failure streak ends the recording with `CaptureFailed`. Each poll checks `CGDisplayIsOnline` first, so a disconnected display still ends the recording immediately with `NoDisplay`.
- **Start/stop**: `startCapture` and `stopCapture` use completion handlers with bounded waits (5 s and 2 s). `stopCapture` is issued on every exit path, including `Drop` and a timed-out start.
- **Fallback: `CaptureContext`**. If the stream can't start (the SCK display lookup or the `addStreamOutput` call fails, or `startCapture` errors or times out), a warning is logged and the worker falls back to the old path. That path takes one `SCScreenshotManager` screenshot per frame, of the same area and size, also in sRGB, with a 5 s timeout per frame. A `NoDisplay` error is not retried. The worker logs which source it picked (`[record] capturing via ...`).

### Frame source on Windows (`capture::RecordingSource`)

It is in `crates/capture/src/capture/windows.rs`:

- **Normal path: DXGI desktop duplication**, through the video recorder of the `xcap` crate that screenshots already use. Windows hands over each new picture of the display. `xcap` copies the region out of it on its own thread and handles rotated displays. As on macOS, each output slot takes the newest frame, or repeats the previous one when the screen has not changed. Windows left out with `WDA_EXCLUDEFROMCAPTURE` do not appear.
- **Pixels**: sizes, positions, the region, the cursor and clicks are all physical pixels, so display scaling needs no conversion. This relies on the app being per-monitor DPI aware, which GPUI's manifest declares. The region is clipped to the display and rounded to even numbers by the same `plan_capture` as on macOS.
- **First frame**: an ordinary (GDI) screenshot of the region. `xcap` skips the first picture when nothing on the screen has changed since, so a still screen would otherwise start black.
- **Cursor**: desktop duplication does not include it, so `draw_cursor` draws it into a copy of each frame. The pixels under the cursor go into a small bitmap, `DrawIconEx` draws on that, and the result goes back. Drawing on the real background makes cursors that invert it (such as the text cursor) come out right. Only the first frame of an animated cursor is drawn.
- **Interruptions**: Windows ends the duplication on a change of display mode, on the lock screen and on an administrator prompt. The source then opens a new one, trying every 200 ms, after dropping the old one (a process may have only one per display). While Windows refuses access (`E_ACCESSDENIED`: the lock screen or an administrator prompt), the video holds the last frame, however long that takes. Any other failure ends the recording after the usual 3 s. If the display changed size, the frame is cut or padded with black to the size the recording started with.
- **Display gone**: the display is found by its device name each time the duplication is reopened. If it is missing, the recording ends with `NoDisplay`.
- **Fallback**: if desktop duplication cannot start, a warning is logged and every frame is a screenshot, as on macOS.
- **Known limit**: `xcap` copies every picture Windows shows, not only the ones that are recorded. A fast 4K display with constant movement costs more processor time than the recording needs.

**SIGPIPE** (macOS): the worker sets `F_SETNOSIGPIPE` on ffmpeg's stdin pipe, so if ffmpeg dies a write fails with `EPIPE` (turned into an error that carries ffmpeg's stderr, e.g. "No space left on device") instead of killing the app.

## Pause / resume

`pause_recording` / `resume_recording` atomically switch the handle between RUNNING and PAUSED (compare-and-swap; they never overwrite STOPPED and report failure once the recording has ended). While paused the worker captures and writes nothing **and freezes its frame clock**, so the output has no gap and no frozen-frame stretch: the video simply continues from the resume point at a constant frame rate.

## Liveness, failures and stop

- `RecordingHandle::is_alive()` is true while the worker is RUNNING or PAUSED and false once the worker thread has exited, including after an error. The UI polls it to detect a recording that died on its own; `stop()` then returns the preserved error.
- Capture errors are logged (rate-limited). After 3 s of consecutive capture failures, or immediately if the display is disconnected (`CaptureError::NoDisplay`), the worker finalizes ffmpeg (keeping what was recorded) and ends with `CaptureFailed`.
- `stop()` closes stdin and waits up to 20 s for ffmpeg to finish the file before killing it. If the worker itself is stuck (for example, blocked writing to a hung ffmpeg), `stop()` kills ffmpeg after 25 s and returns an error, so the caller can never hang indefinitely.

## Failure modes

| Where | Error |
|-------|-------|
| ffmpeg binary missing | `RecordError::FfmpegNotFound` |
| ffmpeg spawn fails (permission, corruption) | `RecordError::FfmpegSpawnFailed` |
| ffmpeg exits or a stdin write fails mid-recording | `RecordError::WriteFailed` with ffmpeg's stderr tail |
| ffmpeg hangs on stop | `RecordError::WriteFailed` (killed after deadline) |
| Capture fails for 3 s, the capture stream dies and cannot be restarted, or the display is disconnected | `RecordError::CaptureFailed` |
| Region off-screen or invalid size | `RecordError::CaptureFailed` at start |

A recording that dies on its own shows up as `is_alive()` turning false; `stop` then returns the preserved error.

## Click ripples

With `show_clicks: true`, `start_recording` starts a `ClickTracker`. On macOS this is a CGEventTap (needs Input Monitoring permission; without it the tap does nothing and no ripples are drawn). On Windows it is a low-level mouse hook (`WH_MOUSE_LL`) on a thread of its own with a message loop. The hook notes the position, button and time of a click and always passes the event on. Windows waits for the hook before it delivers a mouse event, so it does nothing else. Stopping the recording posts `WM_QUIT` to that thread, which removes the hook and ends. For each captured frame the worker takes a snapshot of recent clicks, converts their desktop positions into pixels of the frame, and draws a soft ripple (700ms ease-out) into a copy of the frame before writing it. With clicks off, macOS frames are written straight through; Windows frames still get the cursor.

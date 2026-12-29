# Overview

## Layers

```
app (GPUI)
  |
snapforge-core    use cases: screenshot, recording, AppError
  |
domain, capture, encode, storage
  |
system frameworks + ffmpeg child process
```

`snapforge-draw` draws annotations and is used by the app. The app may also call `capture` and `storage` directly.

## Processes and threads

- **One app process.**
- **ffmpeg = child process** spawned by `snapforge-encode::record::ffmpeg`. Frames are piped over stdin. The released app carries its own small build, see [packaging-macos.md](packaging-macos.md).
- **Capture worker = dedicated thread** inside the encode-layer `RecordingHandle`. It pulls frames and writes them to ffmpeg's stdin.
- **Click event tap = dedicated CFRunLoop thread** (`snapforge-capture::clicks`), polled by the encoder every frame.

## Data flow

Screenshot: capture, annotate, then `snapforge_core::screenshot::save_prerendered` encodes the finished image, optionally copies it and adds it to history.

Recording: see [recording-pipeline.md](recording-pipeline.md).

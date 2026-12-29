# Modules

Map of the code. Update when adding or removing modules.

## Crates

| Path | Purpose | Key items |
|------|---------|-----------|
| `app/` | GPUI interface, package and binary `snapforge`. Being built. | |
| `crates/core` | Use cases that orchestrate the crates below. | `screenshot::{take_screenshot, save_prerendered}`, `recording::{start_recording, stop_recording, pause_recording, resume_recording, RecordingHandle}`, `AppError`, the `*Request` types |
| `crates/draw` | Annotation drawing. | |
| `crates/domain` | Value types shared by every layer (no I/O). | `Rect`, `CaptureFormat`, `LastRegion` |
| `crates/capture` | Screen capture backends and global click tap. | `capture::capture_fullscreen`, `capture::capture_region`, `display_count`, `has/request_permission`, `display_at_point`, `display_scale_factor`, `clicks::macos_tap` (CGEventTap on its own CFRunLoop thread; tracks left and right clicks) |
| `crates/encode` | Image and video encoding. | `format::save_image`, `format::encode_image`, `record::ffmpeg::{start_recording, RecordingHandle}`, `record::RecordConfig` |
| `crates/storage` | Config, clipboard, history. | `clipboard::copy_image_to_clipboard`, `config::AppConfig`, `history::ScreenshotHistory` (mutations `add_entry`/`remove_entry`/`clear`/`update` do load, modify, save under one process-wide lock; durable `write_atomic` = unique temp + fsync + rename), `history::is_incomplete_mp4` |

## Resources and packaging

| Path | Purpose |
|------|---------|
| `assets/icons/AppIcon.icns` | App icon |
| `assets/icons/AppIcon.iconset/` | Source PNGs the .icns is built from |
| `assets/icons/png/` | PNG icons at single sizes |
| `packaging/macos/Info.plist.in` | Info.plist template: `LSUIElement` (accessory app) and the permission usage strings |
| `packaging/macos/build_iconset.py` | Generates the iconset PNGs |
| `packaging/macos/*.sh` | App, DMG, our own ffmpeg and licences. See [packaging-macos.md](packaging-macos.md) |
| `packaging/build_ffmpeg.sh` | Builds the small ffmpeg for macOS and Windows |
| `packaging/windows/` | Windows installer |
| `packaging/ci/` | The checks a pull request must pass |

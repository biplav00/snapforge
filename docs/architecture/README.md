# Architecture

Mental model for Snapforge. Audience: future-me + AI coding agents.

## TL;DR

Snapforge = **Rust crates** plus a **GPUI app** (`app/`) that calls them directly. The app is being built; see the [migration plan](../brainstorm/01-gpui-migration.md).

```
app/            snapforge         GPUI interface
crates/core     snapforge-core    use cases: screenshot, recording, AppError
crates/draw     snapforge-draw    annotation drawing
crates/domain   snapforge-domain  Rect, CaptureFormat, LastRegion
crates/capture  snapforge-capture SCK + xcap fallback + clicks
crates/encode   snapforge-encode  image formats + ffmpeg recording
crates/storage  snapforge-storage config, history, clipboard
```

## Docs

| File | Purpose |
|------|---------|
| [overview.md](overview.md) | Layers, threading, data-flow diagram |
| [modules.md](modules.md) | Every crate: purpose and key items |
| [overlay-and-drawing.md](overlay-and-drawing.md) | Reasons behind the overlay window and drawing code |
| [windows-and-logs.md](windows-and-logs.md) | Reasons behind History, Preferences and the log |
| [menu-shortcuts-notices.md](menu-shortcuts-notices.md) | Reasons behind the menu bar icon, shortcuts and notifications |
| [platform-macos.md](platform-macos.md) | ScreenCaptureKit, CGEventTap, TCC perms, plist keys |
| [recording-pipeline.md](recording-pipeline.md) | Recording end-to-end: config → capture → ffmpeg → file |
| [packaging-macos.md](packaging-macos.md) | Building the app and DMG, our own ffmpeg, licences |
| [future-direction.md](future-direction.md) | Boundary rules and what not to do |

## Invariants worth knowing before changing anything

1. **TCC grants are pinned by code-signing identifier (`com.snapforge.app`)**. Don't change the identifier; users lose Screen Recording permission.
2. **The app calls use cases in `snapforge-core`** for screenshots and recording, not the encoder or history primitives directly.

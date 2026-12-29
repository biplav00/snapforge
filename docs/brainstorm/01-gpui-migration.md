# 01: Move the interface to GPUI

## Goal

Someone presses a shortcut, the screen freezes, they pick an area, draw on it, and copy or save it. That must feel at least as fast as today, and later work the same way on Windows and Linux, from one Rust codebase.

Today the interface is about 10,300 lines of C++/Qt in `qt/src`, joined to the Rust crates by a C interface (`snapforge-ffi`). Capture, encoding, history and settings are already Rust and stay.

## What GPUI 0.3 gives us

Read in the 0.3.0 source and in the package READMEs, not tested by running it.

| Need | GPUI 0.3 | Plan |
|---|---|---|
| Overlay above every app and Space | Yes. `WindowKind::PopUp` is a non-activating panel on macOS (all Spaces, over fullscreen apps) and topmost on Windows | Use it |
| Overlay on Linux | X11: yes. Wayland: only where the desktop supports layer shell | X11 first |
| Tray / menu bar icon | No | `tray-icon` (its `ksni` option avoids GTK on Linux) |
| Global shortcuts | No | `global-hotkey`: macOS, Windows and X11, not Wayland |
| Click-through recording border | Only on Wayland (`set_input_region`) | Small native call per system through the window handle |
| Border hidden from recordings | No | Same: a native call per system |
| Drawing saved into the image file | Only behind the `test-support` feature | See "Drawing" below |
| Screen readers | Yes, through AccessKit | Label our controls |
| Buttons, inputs, lists | Basic parts only | `gpui-kit` (third party) or our own |

GPUI says it is pre-1.0, releases can include breaking changes, and it only supports the latest stable Rust. Its repository pins Rust 1.100. This Mac has 1.99.1, so Rust needs an update first.

## Approaches

**A. New app beside the old one (was recommended).** Add a `snapforge-gpui` crate that calls the Rust crates directly. Qt stays the released app until the new one does everything. Then delete `qt/` and `snapforge-ffi`.
- Good: always something to release, and easy to stop.
- Bad: two interfaces in the repo for a while. Freeze Qt except for bug fixes.

**B. Replace Qt piece by piece in one app.** Both toolkits want to own the app's main loop, so this means a lot of glue code we would throw away.

**C. Delete Qt first, then rebuild (chosen).** The simplest repo, but nothing to release until the end, and no way back if the overlay disappoints.

## Drawing

What you see must match the saved file exactly.

1. **One CPU drawing engine for both (recommended).** Draw annotations with `tiny-skia` into an image, show that image in GPUI, and save the same image. One set of drawing code, and it can be tested without a window. Only the item being drawn is redrawn live. Text needs a font package too (guess: `cosmic-text`).
2. **GPUI draws on screen, a second engine draws the file.** Fastest on screen, but two sets of drawing code that can drift apart.

## Order of work

0. Delete `qt/`; `snapforge-ffi` goes with it.
1. Overlay test: frozen screen, pick an area, draw an arrow, copy. Two monitors, and over a fullscreen app. **Stop and rethink here if it isn't as good as Qt.** Going back means restoring Qt from git.
2. All 12 tools, toolbar, save and copy.
3. Tray, shortcuts, notifications.
4. Recording controls and border.
5. History and Preferences.
6. macOS packaging, with our own small ffmpeg (H.264 and GIF only) instead of the full Homebrew one.
7. Windows: overlay, tray, shortcuts, recording, installer. Then the first release.
8. Linux X11. Wayland is its own project.

## Impact

- **Saved data:** none. Same settings file, history and folders.
- **macOS permissions:** same bundle ID and signing as today, or macOS asks again. A side-by-side test app needs its own ID, so it will ask once for itself.
- **Build:** CMake, Qt and `macdeployqt` go away at the end. ffmpeg stays.
- **Tests:** the Qt tests go away with Qt. Their cases need Rust versions.
- **Recording on Windows and Linux** still needs real work and testing. GPUI does not help with that.

## Not proven yet

- `tray-icon` and `global-hotkey` running inside GPUI's main loop on macOS and Windows.
- How fast a 5K screenshot appears. Step 1 measures it against Qt.
- `gpui-kit` changes often (1.2.0 came out on 2026-12-28), so an update may cost us work.

## Decisions (2026-12-29)

1. **Approach C: delete Qt first**, when building starts. Nothing can be released from this branch until GPUI is ready. The last Qt version stays in git and on `production`.
2. **Same look, tidied.**
3. **macOS and Windows must both work before the first GPUI release.** Linux comes after.
4. **`gpui-kit`** for Preferences and History.

Not decided separately: the CPU drawing engine (option 1 under "Drawing") is the plan unless the overlay test shows it is too slow.

## Sources

- [GPUI repository and README](https://github.com/zed-industries/gpui), and the 0.3.0 source of `gpui`, `gpui_platform_macos`, `gpui_platform_windows` and `gpui_platform_linux`
- [tray-icon](https://github.com/tauri-apps/tray-icon), [global-hotkey](https://github.com/tauri-apps/global-hotkey), [gpui-kit](https://github.com/longbridge/gpui-kit)

# Packaging: macOS

```bash
packaging/macos/build_dmg.sh
```

It needs Rust and the Xcode command line tools, and works on Apple silicon only. Everything lands in `dist/`, which git ignores:

| Output | What |
|--------|------|
| `Snapforge.app` | The app, signed ad hoc as `com.snapforge.app` |
| `Snapforge-<version>.dmg` | What users download |
| `Snapforge-<version>-ffmpeg-sources.tar` | Source of the bundled ffmpeg. Publish it beside the DMG |
| `ffmpeg/` | The built ffmpeg and its downloaded source, reused by the next build |

The version comes from `[workspace.package]` in the root `Cargo.toml`.

## Scripts

In `packaging/macos/`:

| Script | Does |
|--------|------|
| `build_dmg.sh` | Runs the others, assembles, signs and checks the app, makes the DMG |
| `../build_ffmpeg.sh` | Downloads FFmpeg and x264, checks their SHA-256, builds, then encodes a short MP4 and GIF. Windows uses it too |
| `crate_licenses.sh` | Prints the licence files of every Rust crate in the app |
| `collect-sources.sh` | Packs the ffmpeg source |

## Our own ffmpeg

- **Only what we use.** It reads raw video from stdin and writes H.264 MP4 or GIF. It has no network and no other formats. If `ffmpeg_args` in `crates/encode/src/record/ffmpeg.rs` starts using another filter, format or option, add it to the `configure` line **and** to `check` in `build_ffmpeg.sh`. Otherwise recording works with a Homebrew ffmpeg but fails in the released app.
- **stdin is the `fd` protocol.** `-i -` needs `fd`, not `pipe`.
- **It links only to macOS itself**, so there are no libraries to bundle or re-sign.
- **Licence.** x264 makes it GPL-2.0-or-later, so its source must be available for every release. See `packaging/macos/THIRD_PARTY_NOTICES.md`.

**To update it:** change the version and SHA-256 at the top of `build_ffmpeg.sh`. Check FFmpeg against its [release signature](https://ffmpeg.org/download.html#release-verification). x264 has no releases: take the newest commit of its `stable` branch and compare the archive with a git checkout of it.

## Checks before the DMG is made

The script stops if the signature is bad, a program is not arm64, a program links to anything outside macOS, a program is not built for macOS 15.0, or the bundled ffmpeg does not start.

# Third-party notices: Snapforge for macOS

Snapforge ships with the third-party parts below. Their licence texts are in
this folder (`Snapforge.app/Contents/Resources/Licenses/`).

| Part | Licence | Text |
|------|---------|------|
| FFmpeg with x264 (`Contents/MacOS/ffmpeg`) | GPL-2.0-or-later | `COPYING.GPLv2`, `LICENSE-ffmpeg.md` |
| Lucide icons | ISC, some icons MIT | `Lucide-LICENSE.txt` |
| Geist font | SIL Open Font License 1.1 | `Geist-LICENSE.txt` |
| Rust crates | per crate | `Rust-crates.txt` |

## FFmpeg and x264

Snapforge builds its own small `ffmpeg` from unmodified FFmpeg and x264 source,
with x264 linked in. That makes the program GPL-2.0-or-later. Snapforge starts it
as a **separate process** and sends it video frames through a pipe; it does not
link to FFmpeg or x264. `Contents/MacOS/ffmpeg -version` prints the exact version
and build options.

### Source code

The complete source is one archive, `Snapforge-<version>-ffmpeg-sources.tar`. It
holds the exact FFmpeg and x264 source archives and `build_ffmpeg.sh`, the script
that checks and builds them.

**Written offer:** for **three years** from the date we distribute a Snapforge
release, we will give anyone who asks that archive for that release, at no more
than our cost of physically distributing it. Ask by opening an issue at
<https://github.com/biplav00/snapforge/issues> with the Snapforge version.

Upstream projects: <https://ffmpeg.org/> and
<https://code.videolan.org/videolan/x264>.

## Rust crates

`Rust-crates.txt` lists every crate built into the app with its version, licence
and the licence files it publishes. The source of each, including `option-ext`
(MPL-2.0, unmodified), is at `https://crates.io/crates/<name>/<version>`.

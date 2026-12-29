# Snapforge

Fast, lightweight screenshot and screen recording tool with annotation support.

> **This branch is mid-migration.** The Qt interface has been removed and is being rebuilt with [GPUI](https://github.com/zed-industries/gpui), so the app here is not finished and nothing can be released from it. The last Qt version is on the [`production` branch](https://github.com/biplav00/snapforge/tree/production). See the [migration plan](docs/brainstorm/01-gpui-migration.md).

## Features of the released (Qt) app

- **Screenshot with region selection** — Lightshot/Flameshot-style transparent overlay for precise area capture
- **12 annotation tools** — Arrow, Rectangle, Circle, Line, Dotted Line, Freehand, Text, Highlight, Redact, Step Numbers, Color Picker, Measure
- **Draggable annotation toolbar** — Reposition the toolbar anywhere on screen
- **Screen recording** — Record to MP4 (H.264) or GIF via FFmpeg, with live click-ripple visualization
- **System tray integration** — Runs in the menu bar with no dock icon
- **Customizable global hotkeys** — Set your own shortcuts via Preferences
- **Preferences UI with dark mode** — Configure format, quality, hotkeys, and recording settings
- **Auto-copy to clipboard** — Screenshots and finished recordings copied automatically (can be turned off)
- **Remember last region** — Re-capture the same area instantly

## Install

### From a Release (the Qt app)

Requires **macOS 15 (Sequoia) or later** on Apple silicon (the default build is arm64-only).

Download the latest `Snapforge-X.Y.Z.dmg` from the [Releases page](https://github.com/biplav00/snapforge/releases), open it, and drag `Snapforge.app` to `/Applications`.

The `.dmg` is **unsigned** (no Apple Developer ID), so on first launch macOS will block it. Either:

- Right-click `Snapforge.app` → **Open** → confirm in the dialog, **or**
- Remove the quarantine flag from a terminal:

  ```bash
  xattr -dr com.apple.quarantine /Applications/Snapforge.app
  ```

On first screenshot/recording, macOS will prompt for **Screen Recording** permission — grant it in System Settings → Privacy & Security, then **fully quit Snapforge from the menu bar and reopen it**. macOS only applies a newly-granted Screen Recording permission to processes started *after* the grant; without a restart, the running process can't see the grant.

> Snapforge is only ad-hoc signed, so macOS identifies each build by its code hash and treats every new release as a different app: **expect to re-grant Screen Recording (and Input Monitoring, if you use "show clicks") after each update.** If the toggle already looks on but captures fail, remove the stale entry: System Settings → Privacy & Security → Screen Recording → select Snapforge → **–**, then relaunch and grant again. A stable grant across updates needs a Developer ID signature, which this project doesn't use.

### Build from source (this branch)

You need the latest stable [Rust](https://rustup.rs/) (GPUI only supports that) and, for screen recording, [FFmpeg](https://ffmpeg.org/) (`brew install ffmpeg`).

```bash
cargo build --release -p snapforge
```

To build the macOS app and DMG into `dist/` (Apple silicon, no Homebrew needed):

```bash
packaging/macos/build_dmg.sh
```

More in [macOS packaging](docs/architecture/packaging-macos.md).

## Layout

| Path | Contents |
|------|----------|
| `app/` | The GPUI app (package and binary `snapforge`) |
| `crates/` | `domain`, `capture`, `encode`, `storage`, `core` (use cases), `draw` (annotation drawing) |
| `assets/icons/` | App and menu-bar icons |
| `packaging/` | Checks, and macOS and Windows packaging |

More in [docs/architecture](docs/architecture/README.md).

## Development

```bash
cargo build             # build the workspace
packaging/ci/check.sh   # everything a pull request must pass: comments, format, lint, tests
```

Rust code has no comments except `// SAFETY:` notes. Reasons go in [docs/architecture](docs/architecture/README.md).

### Releases

- Every pull request is checked on macOS and Windows. Commits follow [Conventional Commits](https://www.conventionalcommits.org/).
- Every push to `main` opens or updates a release pull request with the next version and the changelog. Merging it is the only step of a release: it tags the version, builds the macOS DMG and the Windows installer, attaches them to the GitHub release and copies them to [biplav00/releases](https://github.com/biplav00/releases).
- To get test builds without releasing, run the Release workflow by hand.

## Third-party licences

The app bundles its own FFmpeg with x264 (GPL-2.0-or-later), Lucide icons (ISC), the Geist font (OFL 1.1) and Rust crates. The licence texts and a written offer for the FFmpeg source ship inside the app, in `Snapforge.app/Contents/Resources/Licenses/`. See [the notices](packaging/macos/THIRD_PARTY_NOTICES.md). The released Qt app also bundles Qt (LGPLv3).

## License

MIT

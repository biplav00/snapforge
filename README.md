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

## Layout

| Path | Contents |
|------|----------|
| `app/` | The GPUI app (package and binary `snapforge`) |
| `crates/` | `domain`, `capture`, `encode`, `storage`, `core` (use cases), `draw` (annotation drawing) |
| `assets/icons/` | App and menu-bar icons |
| `packaging/` | Release scripts and macOS packaging |

More in [docs/architecture](docs/architecture/README.md).

## Development

```bash
cargo build              # build the workspace
cargo test               # run tests
cargo clippy --workspace # lint
cargo fmt --all          # format
packaging/ci/no-comments.py  # fail on comments in Rust code, except // SAFETY: notes
packaging/ci/tests/run.sh  # release versioning/changelog tests
```

### Branch model

- `main` is the default branch. All changes land there through a pull request.
- `production` is the release branch and only receives merges from `main`.

### Versioning

Versions follow [Semantic Versioning](https://semver.org/). The version is set once, under `[workspace.package]` in the root `Cargo.toml`. The next version is computed from the highest `vX.Y.Z` tag and the conventional commits since that tag:

- a breaking change (`type!:`, `type(scope)!:`, or a `BREAKING CHANGE:` footer) bumps the major version;
- a `feat:` commit bumps the minor version;
- everything else bumps the patch version.

Add `[release:major]`, `[release:minor]`, or `[release:patch]` to any commit subject to force the bump for that release. Preview the next version locally with:

```bash
packaging/ci/next-version.sh
```

### CI and releases

There are no GitHub workflows on this branch. They will be written again for the GPUI app, so run the checks above by hand until then. The version and changelog scripts are kept in `packaging/ci/`.

## Third-party licences

Released (Qt) apps bundle FFmpeg (GPL) and Qt (LGPLv3). Their licence texts and a written offer for the source ship inside the app, in `Snapforge.app/Contents/Resources/Licenses/`.

The scripts in `packaging/macos/` that collect these still expect the Qt bundle and are replaced in step 6 of the migration plan.

## License

MIT

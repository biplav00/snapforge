#!/bin/bash
# Build dist/Snapforge-<version>-windows-x64-setup.exe. Run it in Git Bash on
# Windows. Needs Rust, the Visual Studio C++ build tools, Inno Setup 6.3+ and an
# MSYS2 that is reachable as `msys2` (the release workflow sets that up).
set -euo pipefail

cd "$(dirname "$0")/../.."
TRIPLE=x86_64-pc-windows-msvc
FILES=dist/windows
export MSYS2_PATH_TYPE=minimal

VERSION="$(awk '/^\[/ { p = ($0 == "[workspace.package]") } p && /^version = / { gsub(/"/, "", $3); print $3 }' Cargo.toml | tr -d '\r')"
[ -n "$VERSION" ] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }

echo "=== Building Snapforge $VERSION ==="
msys2 -c packaging/build_ffmpeg.sh
# The C++ runtime goes inside the program, so it starts on a PC without it.
RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked -p snapforge --target "$TRIPLE"

echo "=== Collecting files ==="
rm -rf "$FILES"
mkdir -p "$FILES/Licenses"
cp "target/$TRIPLE/release/snapforge.exe" dist/ffmpeg/ffmpeg.exe "$FILES/"
cp LICENSE "$FILES/Licenses/LICENSE.txt"
cp dist/ffmpeg/COPYING.GPLv2 dist/ffmpeg/LICENSE-ffmpeg.md "$FILES/Licenses/"
cp packaging/windows/THIRD_PARTY_NOTICES.md "$FILES/Licenses/"
cp app/assets/fonts/LICENSE "$FILES/Licenses/Geist-LICENSE.txt"
cp app/assets/icons/LICENSE "$FILES/Licenses/Lucide-LICENSE.txt"
packaging/macos/crate_licenses.sh "$TRIPLE" >"$FILES/Licenses/Rust-crates.txt"

echo "=== Verifying ==="
fail() { echo "error: $*" >&2; exit 1; }
# With only Windows' own folders on PATH, a missing DLL shows up here.
PATH="$(cygpath -S)" "$FILES/ffmpeg.exe" -version >/dev/null || fail "the bundled ffmpeg does not run alone"
# Without this manifest entry, positions are wrong on scaled displays.
grep -qai permonitorv2 "$FILES/snapforge.exe" || fail "snapforge.exe has no display scaling manifest"

echo "=== Packaging ==="
ISCC="$(command -v iscc || echo "$PROGRAMFILES (x86)/Inno Setup 6/ISCC.exe")"
MSYS_NO_PATHCONV=1 "$ISCC" "/DAppVersion=$VERSION" "/DSourceDir=$(cygpath -aw "$FILES")" packaging/windows/snapforge.iss
ls -l dist/Snapforge-*

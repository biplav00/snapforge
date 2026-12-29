#!/bin/bash
# Build, into dist/:
#   Snapforge.app
#   Snapforge-<version>.dmg
#   Snapforge-<version>-ffmpeg-sources.tar   (put it beside the DMG in a release)
#
# Needs Rust and the Xcode command line tools.
set -euo pipefail

cd "$(dirname "$0")/../.."
APP=dist/Snapforge.app
MIN_MACOS=15.0
export MACOSX_DEPLOYMENT_TARGET=$MIN_MACOS
TRIPLE=aarch64-apple-darwin

VERSION="$(awk '/^\[/ { p = ($0 == "[workspace.package]") } p && /^version = / { gsub(/"/, "", $3); print $3 }' Cargo.toml)"
[ -n "$VERSION" ] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }
DMG="dist/Snapforge-$VERSION.dmg"

echo "=== Building Snapforge $VERSION ==="
packaging/build_ffmpeg.sh
cargo build --release --locked -p snapforge --target "$TRIPLE"

echo "=== Assembling $APP ==="
rm -rf "$APP"
LICENSES="$APP/Contents/Resources/Licenses"
mkdir -p "$APP/Contents/MacOS" "$LICENSES"
cp "${CARGO_TARGET_DIR:-target}/$TRIPLE/release/snapforge" dist/ffmpeg/ffmpeg "$APP/Contents/MacOS/"
sed "s/@VERSION@/$VERSION/" packaging/macos/Info.plist.in >"$APP/Contents/Info.plist"
cp assets/icons/AppIcon.icns "$APP/Contents/Resources/"
cp packaging/macos/THIRD_PARTY_NOTICES.md "$LICENSES/"
cp dist/ffmpeg/COPYING.GPLv2 dist/ffmpeg/LICENSE-ffmpeg.md "$LICENSES/"
cp app/assets/fonts/LICENSE "$LICENSES/Geist-LICENSE.txt"
cp app/assets/icons/LICENSE "$LICENSES/Lucide-LICENSE.txt"
packaging/macos/crate_licenses.sh "$TRIPLE" >"$LICENSES/Rust-crates.txt"

# The identifier must stay com.snapforge.app: Screen Recording grants use it.
# An ad-hoc signature still changes with every build, so users grant again after
# an update, and Gatekeeper blocks the first launch. Only a Developer ID fixes that.
codesign --force --sign - "$APP/Contents/MacOS/ffmpeg"
codesign --force --sign - --identifier com.snapforge.app "$APP"

echo "=== Verifying $APP ==="
fail() { echo "error: $*" >&2; exit 1; }
codesign --verify --deep --strict "$APP" || fail "bad signature"
plutil -lint "$APP/Contents/Info.plist"
[ "$(plutil -extract LSMinimumSystemVersion raw "$APP/Contents/Info.plist")" = "$MIN_MACOS" ] \
    || fail "Info.plist does not say macOS $MIN_MACOS"
for bin in "$APP"/Contents/MacOS/*; do
    [ "$(lipo -archs "$bin")" = arm64 ] || fail "$bin is not arm64"
    other="$(otool -L "$bin" | tail -n +2 | awk '{ print $1 }' | grep -vE '^(/usr/lib|/System/Library)/' || true)"
    [ -z "$other" ] || fail "$bin links to libraries that are not part of macOS: $other"
    minos="$(otool -l "$bin" | awk '$1 == "minos" { print $2 }')"
    [ "$minos" = "$MIN_MACOS" ] || fail "$bin is built for macOS '$minos', not $MIN_MACOS"
done
"$APP/Contents/MacOS/ffmpeg" -version >/dev/null || fail "the bundled ffmpeg does not run"

echo "=== Packaging $DMG ==="
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Snapforge $VERSION" -srcfolder "$STAGE" -ov -format UDZO -fs HFS+ "$DMG"
codesign --force --sign - "$DMG"
packaging/macos/collect-sources.sh "$VERSION"

du -h "$APP/Contents/MacOS/"* "$DMG"

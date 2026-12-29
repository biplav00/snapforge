#!/bin/bash
# Set the workspace version in the root Cargo.toml to $1 and carry it into
# Cargo.lock.
#
# Run it from anywhere, or set SNAPFORGE_ROOT to the repository root.
set -euo pipefail
NEXT="${1:?usage: bump-version.sh <x.y.z>}"
ROOT="${SNAPFORGE_ROOT:-$(cd "$(dirname "$0")/../.." && pwd)}"
F="$ROOT/Cargo.toml"
awk -v v="$NEXT" '
    /^\[/ { in_package = ($0 == "[workspace.package]") }
    in_package && /^version = / { $0 = "version = \"" v "\""; found = 1 }
    { print }
    END { exit !found }
' "$F" >"$F.tmp" || { rm -f "$F.tmp"; echo "error: no [workspace.package] version in $F" >&2; exit 1; }
mv "$F.tmp" "$F"
# Only the workspace's own entries move; third-party versions stay locked.
cargo update --workspace --quiet --manifest-path "$F"

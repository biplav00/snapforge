#!/bin/bash
# Print the licence texts of every Rust crate built into the app.
#
# Usage: crate_licenses.sh <target-triple>
set -euo pipefail
cd "$(dirname "$0")/../.."
shopt -s nullglob nocaseglob

tree() { cargo tree --locked -p snapforge -e normal --target "$1" --prefix none -f "$2"; }

# "(*)" marks repeats. Our own crates all start with "snapforge".
tree "$1" '{p}|{l}' | sed -e 's/ (\*)$//' -e 's/ (proc-macro)//' | grep -v '^snapforge' | sort -u |
    while IFS='|' read -r crate license; do
        name="${crate% v*}" version="${crate##* v}"
        printf '\n==== %s %s (%s) ====\n' "$name" "$version" "$license"
        dirs=("${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$name-$version")
        [ ${#dirs[@]} -gt 0 ] || { echo "error: no source for $crate" >&2; exit 1; }
        files=("${dirs[0]}"/{licen[cs]e,copying,notice,unlicense}*)
        for f in ${files[@]+"${files[@]}"}; do
            [ ! -f "$f" ] || { printf '\n'; cat "$f"; }
        done
        [ ${#files[@]} -gt 0 ] || echo "No licence file in this crate; see https://crates.io/crates/$name/$version"
    done

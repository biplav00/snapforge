#!/bin/bash
# Every check a change must pass, on macOS and Windows alike.
set -euo pipefail
cd "$(dirname "$0")/../.."
python3 packaging/ci/no-comments.py
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast

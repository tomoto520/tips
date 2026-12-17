#!/usr/bin/env bash
# Build tips-app (GPUI 0.3.0) on macOS.
#
# Prerequisites:
#   - macOS 13+ (Apple Silicon or Intel)
#   - Xcode Command Line Tools (`xcode-select --install`)
#   - Rust stable >= 1.100 (rustup default stable; gpui 0.3.0 needs APIs
#     stabilized after 1.96, verified with 1.100.1 on Linux)
#   - rusqlite is built with `bundled`, so no system SQLite is required
#
# Usage:
#   scripts/build-macos.sh [--debug]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

PROFILE="release"
CARGO_FLAGS=(--release)
if [[ "${1:-}" == "--debug" ]]; then
  PROFILE="debug"
  CARGO_FLAGS=()
fi

cargo build -p tips-app "${CARGO_FLAGS[@]}"
echo "Built: $ROOT/target/$PROFILE/tips-app"

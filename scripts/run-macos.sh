#!/usr/bin/env bash
# Run tips-app on macOS with the M0 verification report + peer window.
#
# Usage:
#   scripts/run-macos.sh [--release] [--debug] [--locale zh-CN] [--no-build] [extra args...]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

PROFILE="debug"
BUILD=1
LOCALE="zh-CN"
EXTRA=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release) PROFILE="release"; shift ;;
    --debug) PROFILE="debug"; shift ;;
    --no-build) BUILD=0; shift ;;
    --locale) LOCALE="$2"; shift 2 ;;
    *) EXTRA+=("$1"); shift ;;
  esac
done

if [[ "$BUILD" == "1" ]]; then
  if [[ "$PROFILE" == "release" ]]; then
    "$ROOT/scripts/build-macos.sh"
  else
    "$ROOT/scripts/build-macos.sh" --debug
  fi
fi

OUT="$ROOT/m0-output/macos"
mkdir -p "$OUT"
BIN="$ROOT/target/$PROFILE/tips-app"

echo "==> $BIN --locale $LOCALE --peer-window"
exec "$BIN" \
  --data-dir "$OUT/data" \
  --report "$OUT/report.json" \
  --locale "$LOCALE" \
  --peer-window \
  "${EXTRA[@]}"

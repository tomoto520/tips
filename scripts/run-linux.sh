#!/usr/bin/env bash
# Run the Tips MVP app on Linux/X11 (or under Xvfb).
#
# Usage:
#   scripts/run-linux.sh [extra tips-app args...]
#
# Environment:
#   DISPLAY            X display to use (default :0; Xvfb suggested in CI)
#   TIPS_DATA_DIR      SQLite data directory (default ./mvp-output/run/data)
#   TIPS_REPORT        JSON report path (default ./mvp-output/run/report.json)
#   TIPS_CARGO_FLAGS   Extra flags for cargo build, e.g.
#                      "--no-default-features --features fallback-ui"
#   TIPS_NO_BUILD=1    Skip cargo build and use target/debug/tips-app as-is
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

DATA_DIR="${TIPS_DATA_DIR:-$ROOT/mvp-output/run/data}"
REPORT="${TIPS_REPORT:-$ROOT/mvp-output/run/report.json}"
DISPLAY="${DISPLAY:-:0}"
# shellcheck disable=SC2206
CARGO_FLAGS=(${TIPS_CARGO_FLAGS:-})

mkdir -p "$DATA_DIR" "$(dirname "$REPORT")"

if [[ "${TIPS_NO_BUILD:-0}" != "1" ]]; then
  cargo build -p tips-app "${CARGO_FLAGS[@]}"
fi

# Some desktops do not export DBUS_SESSION_BUS_ADDRESS to non-session shells.
if [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
  for pid in $(pgrep -x xfwm4 2>/dev/null || true); do
    addr="$(tr '\0' '\n' < "/proc/$pid/environ" 2>/dev/null | grep '^DBUS_SESSION_BUS_ADDRESS=' | head -1 || true)"
    if [[ -n "$addr" ]]; then
      export "$addr"
      break
    fi
  done
fi

echo "DISPLAY=$DISPLAY DATA_DIR=$DATA_DIR REPORT=$REPORT"
if [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
  echo "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS"
  # Start a standalone StatusNotifierWatcher host if none exists and the
  # helper (gtk-sni-tray-standalone) is installed. This is only for tray
  # verification on minimal desktops without a tray panel.
  if command -v gtk-sni-tray-standalone >/dev/null 2>&1; then
    has_watcher="$(dbus-send --session --dest=org.freedesktop.DBus --type=method_call \
      --print-reply /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
      string:org.kde.StatusNotifierWatcher 2>/dev/null | grep -c 'boolean true' || true)"
    if [[ "$has_watcher" == "0" && "${TIPS_NO_TRAY_HOST:-0}" != "1" ]]; then
      gtk-sni-tray-standalone --watcher --top --beginning --no-strut >/tmp/tips-sni-tray-host.log 2>&1 &
      echo "started gtk-sni-tray-standalone --watcher (pid $!)"
      sleep 1
    fi
  fi
fi

exec env DISPLAY="$DISPLAY" ./target/debug/tips-app \
  --data-dir "$DATA_DIR" \
  --report "$REPORT" \
  "$@"

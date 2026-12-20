#!/usr/bin/env bash
# M0 Linux verification harness.
#
# Launches the real app on the current X display, exercises every M0 item with
# xdotool / xprop / xwininfo / dbus-send, and writes raw evidence plus a
# pass/fail summary to --out (default: m0-output/linux).
#
# Requirements on the host:
#   X display (Xorg + WM or Xvfb + a WM), xdotool, xprop, xwininfo, wmctrl,
#   dbus-send, python3. Optional: scrot (screenshot), dbus session bus,
#   gtk-sni-tray-standalone (standalone StatusNotifier watcher host).
#
# Usage:
#   scripts/verify-linux.sh [--out DIR] [--locale zh-CN] [--no-build]
#
# Environment:
#   DISPLAY            X display (default :99)
#   TIPS_CARGO_FLAGS   Extra cargo flags, e.g.
#                      "--no-default-features --features fallback-ui"
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

OUT="$ROOT/m0-output/linux"
LOCALE="zh-CN"
DO_BUILD=1
while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --locale) LOCALE="$2"; shift 2 ;;
    --no-build) DO_BUILD=0; shift ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done

DISPLAY="${DISPLAY:-:99}"
export DISPLAY
# shellcheck disable=SC2206
CARGO_FLAGS=(${TIPS_CARGO_FLAGS:-})
BIN="$ROOT/target/debug/tips-app"

rm -rf "$OUT"
mkdir -p "$OUT"
SUMMARY="$OUT/summary.txt"
: > "$SUMMARY"
PASS=0
FAIL=0
APP_PID=""
TRAY_HOST_PID=""

cleanup() {
  if [[ -n "$APP_PID" ]] && kill -0 "$APP_PID" 2>/dev/null; then
    kill "$APP_PID" 2>/dev/null || true
  fi
  if [[ -n "$TRAY_HOST_PID" ]] && kill -0 "$TRAY_HOST_PID" 2>/dev/null; then
    kill "$TRAY_HOST_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

record() { # name status detail
  local name="$1" status="$2" detail="${3:-}"
  if [[ "$status" == "PASS" ]]; then
    PASS=$((PASS + 1))
  else
    FAIL=$((FAIL + 1))
  fi
  printf '[%s] %s — %s\n' "$status" "$name" "$detail" | tee -a "$SUMMARY"
}

jget() { # file dotted.path
  python3 - "$1" "$2" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    value = json.load(f)
for key in sys.argv[2].split('.'):
    value = value[int(key)] if key.isdigit() else value[key]
if isinstance(value, bool):
    print("true" if value else "false")
elif value is None:
    print("null")
else:
    print(value)
PY
}

xwin_xy() { # window-id -> "x y"
  xwininfo -id "$1" 2>/dev/null | awk '
    /Absolute upper-left X/ {x=$NF}
    /Absolute upper-left Y/ {y=$NF}
    END {print x, y}'
}
xwin_wh() { # window-id -> "w h"
  xwininfo -id "$1" 2>/dev/null | awk '
    /^  Width:/ {w=$NF}
    /^  Height:/ {h=$NF}
    END {print w, h}'
}

echo "==> environment"
{
  echo "date: $(date -u +%FT%TZ)"
  echo "DISPLAY=$DISPLAY"
  echo "kernel: $(uname -a)"
  echo "rustc: $(rustc --version 2>&1)"
  echo "cargo: $(cargo --version 2>&1)"
  echo "WM: $(wmctrl -m 2>&1 | tr '\n' ' ')"
  echo "screen: $(xdpyinfo 2>/dev/null | awk '/dimensions:/ {print $2}')"
} > "$OUT/environment.txt"
cat "$OUT/environment.txt"

# --- Build -----------------------------------------------------------------
if [[ "$DO_BUILD" == "1" ]]; then
  if cargo build -p tips-app "${CARGO_FLAGS[@]}" > "$OUT/build.log" 2>&1; then
    record "build (tips-app${CARGO_FLAGS[*]:+ ${CARGO_FLAGS[*]}})" PASS "cargo build succeeded"
  else
    record "build (tips-app)" FAIL "cargo build failed; see $OUT/build.log"
    tail -40 "$OUT/build.log"
    exit 1
  fi
else
  record "build" PASS "--no-build (using existing $BIN)"
fi
if [[ ! -x "$BIN" ]]; then
  record "binary present" FAIL "$BIN missing"
  exit 1
fi

# --- Core unit tests (snap / sqlite / i18n) --------------------------------
if cargo test -p tips-core > "$OUT/core-tests.log" 2>&1; then
  CORE_RESULT="$(grep -E '^test result:' "$OUT/core-tests.log" | head -1)"
  record "core unit tests (snap/sqlite/i18n)" PASS "$CORE_RESULT"
else
  record "core unit tests (snap/sqlite/i18n)" FAIL "see $OUT/core-tests.log"
  tail -20 "$OUT/core-tests.log"
fi

# --- D-Bus session bus discovery -------------------------------------------
DBUS_SOURCE="none"
if [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
  DBUS_SOURCE="environment"
else
  for pid in $(pgrep -x xfwm4 2>/dev/null || true) $(pgrep -x xfce4-session 2>/dev/null || true); do
    addr="$(tr '\0' '\n' < "/proc/$pid/environ" 2>/dev/null | grep '^DBUS_SESSION_BUS_ADDRESS=' | head -1 || true)"
    if [[ -n "$addr" ]]; then
      eval "export $addr"
      DBUS_SOURCE="proc/$pid"
      break
    fi
  done
fi
echo "DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-<unset>} (source: $DBUS_SOURCE)" | tee -a "$OUT/environment.txt"

TRAY_HOST_STATUS="not needed"
if [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
  WATCHER_OWNED="$(dbus-send --session --dest=org.freedesktop.DBus --type=method_call --print-reply \
    /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
    string:org.kde.StatusNotifierWatcher 2>/dev/null | grep -c 'boolean true' || true)"
  if [[ "$WATCHER_OWNED" == "0" ]] && command -v gtk-sni-tray-standalone >/dev/null 2>&1; then
    gtk-sni-tray-standalone --watcher --top --beginning --no-strut > "$OUT/tray-host.log" 2>&1 &
    TRAY_HOST_PID=$!
    for _ in $(seq 1 20); do
      sleep 0.25
      WATCHER_OWNED="$(dbus-send --session --dest=org.freedesktop.DBus --type=method_call --print-reply \
        /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner \
        string:org.kde.StatusNotifierWatcher 2>/dev/null | grep -c 'boolean true' || true)"
      [[ "$WATCHER_OWNED" != "0" ]] && break
    done
    if [[ "$WATCHER_OWNED" != "0" ]]; then
      TRAY_HOST_STATUS="started gtk-sni-tray-standalone --watcher (pid $TRAY_HOST_PID)"
    else
      TRAY_HOST_STATUS="gtk-sni-tray-standalone failed to start watcher; see tray-host.log"
    fi
  elif [[ "$WATCHER_OWNED" != "0" ]]; then
    TRAY_HOST_STATUS="preexisting StatusNotifierWatcher"
  else
    TRAY_HOST_STATUS="no StatusNotifierWatcher and no gtk-sni-tray-standalone helper"
  fi
else
  TRAY_HOST_STATUS="no session D-Bus address"
fi
echo "tray host: $TRAY_HOST_STATUS" | tee -a "$OUT/environment.txt"

# --- Launch app ------------------------------------------------------------
pkill -x tips-app 2>/dev/null || true
sleep 0.5
REPORT="$OUT/report.json"
setsid "$BIN" \
  --data-dir "$OUT/data" \
  --report "$REPORT" \
  --locale "$LOCALE" \
  --peer-window \
  > "$OUT/app.log" 2>&1 < /dev/null &
APP_PID=$!
echo "$APP_PID" > "$OUT/app.pid"

READY=0
for _ in $(seq 1 60); do
  sleep 0.5
  if ! kill -0 "$APP_PID" 2>/dev/null; then
    break
  fi
  if [[ -f "$REPORT" ]]; then
    raw="$(jget "$REPORT" window.raw_handle 2>/dev/null || true)"
    if [[ "$raw" == x11:0x* ]]; then
      READY=1
      break
    fi
  fi
done
if [[ "$READY" != "1" ]]; then
  record "app startup" FAIL "window/report not ready; see $OUT/app.log"
  tail -30 "$OUT/app.log"
  exit 1
fi
# Let initial placement/EWMH retries settle and snapping arm.
sleep 2.2

MAIN="$(jget "$REPORT" window.raw_handle | sed 's/^x11://')"
PEER="$(wmctrl -lG 2>/dev/null | awk '$5==300 && $6==220 {print $1; exit}')"
echo "MAIN=$MAIN PEER=${PEER:-<not found>}" | tee -a "$OUT/environment.txt"

# --- Window: borderless ----------------------------------------------------
xprop -id "$MAIN" _MOTIF_WM_HINTS _NET_FRAME_EXTENTS _NET_WM_STATE WM_STATE > "$OUT/xprop-main.txt" 2>&1
xwininfo -id "$MAIN" > "$OUT/xwininfo-main.txt" 2>&1
wmctrl -lG > "$OUT/wmctrl.txt" 2>&1
MOTIF_OK=0
if grep -q '_MOTIF_WM_HINTS.*0x2, 0x0, 0x0, 0x0, 0x0' "$OUT/xprop-main.txt"; then
  MOTIF_OK=1
fi
EXTENTS_OK=0
if grep -q '_NET_FRAME_EXTENTS.*0, 0, 0, 0' "$OUT/xprop-main.txt"; then
  EXTENTS_OK=1
fi
if [[ "$MOTIF_OK" == "1" && "$EXTENTS_OK" == "1" ]]; then
  record "borderless window" PASS "_MOTIF_WM_HINTS decorations=0, _NET_FRAME_EXTENTS=0,0,0,0"
else
  record "borderless window" FAIL "see xprop-main.txt: $(grep -E '_MOTIF_WM_HINTS|_NET_FRAME_EXTENTS' "$OUT/xprop-main.txt" | tr '\n' ';')"
fi

# --- Window: always on top -------------------------------------------------
if grep -q '_NET_WM_STATE.*_NET_WM_STATE_ABOVE' "$OUT/xprop-main.txt"; then
  record "always-on-top window" PASS "_NET_WM_STATE contains _NET_WM_STATE_ABOVE (set by WM)"
else
  record "always-on-top window" FAIL "see xprop-main.txt: $(grep '_NET_WM_STATE' "$OUT/xprop-main.txt" | tr '\n' ';')"
fi

# --- Initial placement -----------------------------------------------------
read -r MX MY <<< "$(xwin_xy "$MAIN")"
read -r MW MH <<< "$(xwin_wh "$MAIN")"
if [[ "$MX" == "100" && "$MY" == "100" && "$MW" == "380" && "$MH" == "680" ]]; then
  record "initial window placement" PASS "main at ${MX},${MY} size ${MW}x${MH}"
else
  record "initial window placement" FAIL "main at ${MX},${MY} size ${MW}x${MH} (expected 100,100 380x680)"
fi
if [[ -n "$PEER" ]]; then
  read -r PX PY <<< "$(xwin_xy "$PEER")"
  read -r PW PH <<< "$(xwin_wh "$PEER")"
  if [[ "$PX" == "760" && "$PY" == "220" && "$PW" == "300" && "$PH" == "220" ]]; then
    record "peer window placement" PASS "peer at ${PX},${PY} size ${PW}x${PH}"
  else
    record "peer window placement" FAIL "peer at ${PX},${PY} size ${PW}x${PH} (expected 760,220 300x220)"
  fi
else
  record "peer window placement" FAIL "peer window not found in wmctrl -lG"
fi

# --- Always-on-top stacking behavior ---------------------------------------
if [[ -n "$PEER" ]]; then
  xdotool windowactivate "$PEER" >/dev/null 2>&1 || true
  sleep 0.4
  STACK="$(xprop -root _NET_CLIENT_LIST_STACKING 2>/dev/null)"
  STACK_OK="$(python3 - "$MAIN" "$PEER" "$STACK" <<'PY'
import sys
main = int(sys.argv[1], 16)
peer = int(sys.argv[2], 16)
ids = [int(x, 16) for x in sys.argv[3].replace(",", " ").split() if x.startswith("0x")]
print("true" if main in ids and peer in ids and ids.index(main) > ids.index(peer) else "false")
PY
)"
  if [[ "$STACK_OK" == "true" ]]; then
    record "always-on-top stacking" PASS "after activating peer, main is still above peer in _NET_CLIENT_LIST_STACKING"
  else
    record "always-on-top stacking" FAIL "stacking order not as expected: $STACK"
  fi
fi

# --- Screen / window edge snapping ----------------------------------------
snap_events() {
  python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["snap"]["events"]))' "$REPORT"
}

move_case() { # label x y expected_x expected_y expect_new_event(1/0)
  local label="$1" x="$2" y="$3" ex="$4" ey="$5" want_event="$6"
  local before after_ax after_ay new_count
  before="$(snap_events 2>/dev/null || echo 0)"
  xdotool windowmove "$MAIN" "$x" "$y" >/dev/null 2>&1 || true
  sleep 0.75
  read -r after_ax after_ay <<< "$(xwin_xy "$MAIN")"
  new_count="$(snap_events 2>/dev/null || echo 0)"
  if [[ "$after_ax" == "$ex" && "$after_ay" == "$ey" ]] && \
     { [[ "$want_event" == "0" && "$new_count" == "$before" ]] || [[ "$want_event" == "1" && "$new_count" -gt "$before" ]]; }; then
    record "$label" PASS "move($x,$y) -> actual($after_ax,$after_ay) expected($ex,$ey), snap events +$((new_count - before))"
  else
    record "$label" FAIL "move($x,$y) -> actual($after_ax,$after_ay) expected($ex,$ey), events $before->$new_count"
  fi
}

move_case "snap: screen left/top"        5    7    0    0    1
move_case "snap: screen right/bottom"    990  350  984  344  1
move_case "snap: outside threshold"      300  300  300  300  0
move_case "snap: peer right/top edge"    1066 225  1060 220  1
move_case "snap: peer left adjacency"    374  120  380  120  1
cp "$REPORT" "$OUT/report-after-snap.json"

# --- Global hotkey ---------------------------------------------------------
hk_count() {
  python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["hotkey_events"]))' "$REPORT"
}
HK_BEFORE="$(hk_count)"
xdotool windowactivate "$MAIN" >/dev/null 2>&1 || true
xdotool windowfocus "$MAIN" >/dev/null 2>&1 || true
sleep 0.3
xdotool key ctrl+alt+space >/dev/null 2>&1 || true
sleep 0.9
HK_AFTER="$(hk_count)"
if [[ "$HK_AFTER" -gt "$HK_BEFORE" ]]; then
  record "global hotkey (Ctrl+Alt+Space)" PASS "xdotool key triggered event ($HK_BEFORE -> $HK_AFTER)"
else
  record "global hotkey (Ctrl+Alt+Space)" FAIL "no event received (registered=$(jget "$REPORT" hotkey.registered), error=$(jget "$REPORT" hotkey.error))"
fi
grep -E "global hotkey" "$OUT/app.log" > "$OUT/hotkey.log" 2>&1 || true

# --- Single-instance IPC wake ----------------------------------------------
IPC_READY="$(jget "$REPORT" instance.ipc_ready 2>/dev/null || echo false)"
WAKE_BEFORE="$(jget "$REPORT" instance.wake_requests 2>/dev/null || echo 0)"
if [[ -n "$PEER" ]]; then
  xdotool windowactivate "$PEER" >/dev/null 2>&1 || true
  sleep 0.4
fi
DUP_OUT="$(timeout 10 "$BIN" --data-dir "$OUT/data" --no-tray --no-hotkey 2>&1)"
DUP_CODE=$?
WAKE_OK=0
WAKE_AFTER="$WAKE_BEFORE"
for _ in $(seq 1 30); do
  sleep 0.25
  WAKE_AFTER="$(jget "$REPORT" instance.wake_requests 2>/dev/null || echo 0)"
  if [[ "${WAKE_AFTER:-0}" -gt "${WAKE_BEFORE:-0}" ]]; then
    WAKE_OK=1
    break
  fi
done
sleep 0.3
ACTIVE="$(xdotool getactivewindow 2>/dev/null || true)"
MAIN_DEC="$(python3 -c 'import sys; print(int(sys.argv[1], 16))' "$MAIN" 2>/dev/null || echo '')"
STACK_AFTER="$(xprop -root _NET_CLIENT_LIST_STACKING 2>/dev/null)"
STACK_WAKE_OK="$(python3 - "$MAIN" "$PEER" "$STACK_AFTER" <<'PY'
import sys
main = int(sys.argv[1], 16)
peer_hex = sys.argv[2]
ids = [int(x, 16) for x in sys.argv[3].replace(",", " ").split() if x.startswith("0x")]
ok = main in ids
if peer_hex:
    peer = int(peer_hex, 16)
    ok = ok and peer in ids and ids.index(main) > ids.index(peer)
else:
    ok = ok and bool(ids) and ids[-1] == main
print("true" if ok else "false")
PY
)"
if [[ "$DUP_CODE" == "3" && "$DUP_OUT" == *"already running"* && "$IPC_READY" == "true" && "$WAKE_OK" == "1" && "$ACTIVE" == "$MAIN_DEC" && "$STACK_WAKE_OK" == "true" ]]; then
  record "single-instance IPC wake" PASS "second launch exited 3; show-window delivered (wake_requests $WAKE_BEFORE -> $WAKE_AFTER), main active and above peer"
else
  record "single-instance IPC wake" FAIL "exit=$DUP_CODE ipc_ready=$IPC_READY wake=$WAKE_OK active='$ACTIVE' main='$MAIN_DEC' stack_ok=$STACK_WAKE_OK"
fi

# --- Tray ------------------------------------------------------------------
TRAY_INIT="$(jget "$REPORT" tray.initialized 2>/dev/null || echo false)"
TRAY_ERR="$(jget "$REPORT" tray.error 2>/dev/null || echo null)"
if [[ "$TRAY_INIT" == "true" ]]; then
  if [[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]] && \
     dbus-send --session --dest=org.kde.StatusNotifierWatcher --type=method_call --print-reply \
       /StatusNotifierWatcher org.freedesktop.DBus.Properties.Get \
       string:org.kde.StatusNotifierWatcher string:RegisteredStatusNotifierItems \
       > "$OUT/tray-watcher.txt" 2>&1 && \
     grep -q 'StatusNotifierItem' "$OUT/tray-watcher.txt"; then
    ITEM_COUNT="$(grep -c 'StatusNotifierItem' "$OUT/tray-watcher.txt" || true)"
    record "tray icon (ksni D-Bus)" PASS "StatusNotifierItem registered with org.kde.StatusNotifierWatcher ($ITEM_COUNT reference(s)); host: $TRAY_HOST_STATUS"
  elif [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then
    record "tray icon (ksni D-Bus)" FAIL "D-Bus session bus unavailable; raw error: $TRAY_ERR"
  else
    record "tray icon (ksni D-Bus)" FAIL "no StatusNotifierWatcher accepted the item; host: $TRAY_HOST_STATUS; raw tray error: $TRAY_ERR"
  fi
else
  record "tray icon (ksni D-Bus)" FAIL "tray not initialized; raw error: $TRAY_ERR"
fi
grep -i "tray" "$OUT/app.log" > "$OUT/tray.log" 2>&1 || true

# --- SQLite / i18n from the running app report -----------------------------
DB_OK="$(python3 - "$REPORT" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))["db"]
ok = (
    d["error"] is None
    and d["schema_version"] == 4
    and d["journal_mode"].lower() == "wal"
    and d["foreign_keys"] is True
    and d["integrity_check"] == "ok"
    and d["fts5_compiled"] is True
    and [m["version"] for m in d["newly_applied"]] == [1, 2, 3, 4]
    and "Welcome to Tips" in d["fts5_hits"]
    and d["note_count"] >= 2
)
print("true" if ok else "false")
PY
)"
if [[ "$DB_OK" == "true" ]]; then
  record "SQLite init + migration + WAL + FTS5" PASS "schema v4, newly applied [1,2,3,4], journal=wal, FTS5 hit 'Welcome to Tips'"
else
  record "SQLite init + migration + WAL + FTS5" FAIL "see report.json db section: $(jget "$REPORT" db.error)"
fi

I18N_OK="$(python3 - "$REPORT" "$LOCALE" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))["i18n"]
ok = d["locale"] == sys.argv[2] and bool(d["title"]) and not d["missing_keys"]
print("true" if ok else "false")
PY
)"
if [[ "$I18N_OK" == "true" ]]; then
  record "i18n skeleton (zh-CN active)" PASS "locale=$LOCALE title=$(jget "$REPORT" i18n.title), no missing keys"
else
  record "i18n skeleton (zh-CN active)" FAIL "see report.json i18n section"
fi

# --- Tray menu labels + dynamic refresh on language toggle ------------------
tray_labels_ok() { # report expected_locale min_refresh -> true/false
  python3 - "$1" "$2" "$3" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))
tray = report["tray"]
locale = sys.argv[2]
expected = (
    ["打开 tips", "快速记录笔记", "新建待办", "取消置顶", "设置", "调试终端", "退出 tips"]
    if locale == "zh-CN"
    else ["Open tips", "Quick capture note", "New todo", "Unpin window", "Settings", "Debug terminal", "Quit tips"]
)
ok = (
    tray["initialized"] is True
    and tray["menu_locale"] == locale
    and tray["menu_items"] == expected
    and tray["refresh_count"] >= int(sys.argv[3])
    and report["i18n"]["locale"] == locale
)
print("true" if ok else "false")
PY
}
if [[ "$TRAY_INIT" == "true" ]]; then
  if [[ "$(tray_labels_ok "$REPORT" "$LOCALE" 0)" == "true" ]]; then
    record "tray menu labels (initial $LOCALE)" PASS "labels=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["tray"]["menu_items"])' "$REPORT")"
  else
    record "tray menu labels (initial $LOCALE)" FAIL "see tray section in $REPORT"
  fi
  SWITCH_LOCALE="en"
  if [[ "$LOCALE" != "zh-CN" ]]; then SWITCH_LOCALE="zh-CN"; fi
  xdotool key Escape >/dev/null 2>&1 || true # close quick capture opened by the global hotkey
  sleep 0.4
  read -r CX CY <<< "$(xwin_xy "$MAIN")"
  # v3 layout: language toggle lives in Settings (header gear), not in the header.
  xdotool mousemove "$((CX + 303))" "$((CY + 43))" click 1 >/dev/null 2>&1 || true
  sleep 0.9
  if [[ "$SWITCH_LOCALE" == "en" ]]; then
    xdotool mousemove "$((CX + 302))" "$((CY + 286))" click 1 >/dev/null 2>&1 || true
  else
    xdotool mousemove "$((CX + 270))" "$((CY + 286))" click 1 >/dev/null 2>&1 || true
  fi
  sleep 0.9
  cp "$REPORT" "$OUT/report-after-locale-switch.json"
  STEP1_OK="$(tray_labels_ok "$REPORT" "$SWITCH_LOCALE" 1)"
  if [[ "$LOCALE" == "en" ]]; then
    xdotool mousemove "$((CX + 302))" "$((CY + 286))" click 1 >/dev/null 2>&1 || true
  else
    xdotool mousemove "$((CX + 270))" "$((CY + 286))" click 1 >/dev/null 2>&1 || true
  fi
  sleep 0.9
  cp "$REPORT" "$OUT/report-after-locale-restore.json"
  STEP2_OK="$(tray_labels_ok "$REPORT" "$LOCALE" 2)"
  if [[ "$STEP1_OK" == "true" && "$STEP2_OK" == "true" ]]; then
    record "tray menu dynamic refresh" PASS "toggled $LOCALE -> $SWITCH_LOCALE -> $LOCALE; labels + tooltip refreshed in place (refresh_count=$(jget "$REPORT" tray.refresh_count))"
  else
    record "tray menu dynamic refresh" FAIL "step1=$STEP1_OK step2=$STEP2_OK; see report-after-locale-*.json"
  fi
else
  record "tray menu labels (initial $LOCALE)" FAIL "tray not initialized"
  record "tray menu dynamic refresh" FAIL "tray not initialized"
fi

# --- Screenshot evidence ---------------------------------------------------
if command -v scrot >/dev/null 2>&1; then
  scrot -o "$OUT/screenshot.png" >/dev/null 2>&1 || true
fi

# --- Second run: reopen DB (idempotent migrations) + English locale --------
kill "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
APP_PID=""
sleep 0.5

REPORT_EN="$OUT/report-en.json"
setsid "$BIN" \
  --data-dir "$OUT/data" \
  --report "$REPORT_EN" \
  --locale "en" \
  --no-tray --no-hotkey \
  > "$OUT/app-en.log" 2>&1 < /dev/null &
APP_PID=$!
READY2=0
for _ in $(seq 1 40); do
  sleep 0.5
  if ! kill -0 "$APP_PID" 2>/dev/null; then break; fi
  if [[ -f "$REPORT_EN" ]] && [[ "$(jget "$REPORT_EN" window.raw_handle 2>/dev/null || true)" == x11:0x* ]]; then
    READY2=1
    break
  fi
done
sleep 0.5
if [[ "$READY2" == "1" ]]; then
  EN_OK="$(python3 - "$REPORT_EN" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
db = d["db"]
i18n = d["i18n"]
ok = (
    db["newly_applied"] == []
    and db["schema_version"] == 4
    and db["note_count"] >= 2
    and i18n["locale"] == "en"
    and "Tech Spike" in i18n["title"]
    and not i18n["missing_keys"]
)
print("true" if ok else "false")
PY
)"
  if [[ "$EN_OK" == "true" ]]; then
    record "SQLite reopen (idempotent migrations)" PASS "newly_applied=[] on second open, schema v4 preserved"
    record "i18n runtime locale (en)" PASS "locale=en title=$(jget "$REPORT_EN" i18n.title)"
  else
    record "SQLite reopen + i18n en" FAIL "see $REPORT_EN"
  fi
else
  record "SQLite reopen + i18n en" FAIL "second run did not produce a window/report"
fi
kill "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
APP_PID=""

echo
echo "================ SUMMARY ================"
cat "$SUMMARY"
echo "PASS=$PASS FAIL=$FAIL"
echo "evidence dir: $OUT"
if [[ "$FAIL" -eq 0 ]]; then
  exit 0
else
  exit 1
fi

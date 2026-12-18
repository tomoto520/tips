#!/usr/bin/env bash
# Focused UI interaction audit harness (Linux X11 + xfwm4).
#
# Covers the interaction defects fixed in the UI self-audit:
#   1. 360px English settings: wrapped font buttons remain clickable; checkbox
#      labels are clickable and checked checkboxes render their check icon.
#   2. Todos: title click toggles completion; Add keeps input focus; checked
#      state renders the icon.
#   3. 360px image dialog: fits the content area, Escape / backdrop dismiss it
#      and return keyboard focus to the editor.
#   4. Empty notes state: single empty prompt without duplicated list/editor copy.
#   5. Restore sync: restoring a backup refreshes theme/locale/font/opacity/
#      debug-terminal/schedule in the live UI and report.
#   6. Window close: pending autosave is flushed before exit.
#   7. Keyboard focus: Tab reaches tabs and note cards; Enter/Space activates them.
#
# Screenshots/logs/reports go to --out (default mvp-output/ui-audit).
#
# Requirements: X display (1364x1024, WM=xfwm4), xdotool, wmctrl, scrot,
# python3 (sqlite3 module).
#
# Usage:
#   scripts/verify-ui-audit-linux.sh [--out DIR] [--no-build]
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

OUT="$ROOT/mvp-output/ui-audit"
DO_BUILD=1
while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --no-build) DO_BUILD=0; shift ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done

DISPLAY="${DISPLAY:-:99}"
export DISPLAY
BIN="$ROOT/target/debug/tips-app"

rm -rf "$OUT"
mkdir -p "$OUT/sessions"
SUMMARY="$OUT/summary.txt"
: > "$SUMMARY"
PASS=0
FAIL=0
APP_PID=""
WID=""
DATA=""
REPORT=""
WX=100
WY=100

cleanup() {
  stop_app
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

check_eq() { # name actual expected
  if [[ "$2" == "$3" ]]; then
    record "$1" PASS "$2"
  else
    record "$1" FAIL "expected '$3', got '$2'"
  fi
}

check_contains() { # name actual needle
  if [[ "$2" == *"$3"* ]]; then
    record "$1" PASS "contains '$3'"
  else
    record "$1" FAIL "expected to contain '$3', got '$2'"
  fi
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

db_get() { # db sql
  python3 - "$1" "$2" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
row = con.execute(sys.argv[2]).fetchone()
print("" if row is None or row[0] is None else row[0])
PY
}

# UI coordinates are relative to the main window origin.
click_rel() { # x y
  xdotool mousemove "$((WX + $1))" "$((WY + $2))" click 1 >/dev/null 2>&1 || true
}
move_rel() { # x y
  xdotool mousemove "$((WX + $1))" "$((WY + $2))" >/dev/null 2>&1 || true
}
wheel_down() { # x y repeat
  move_rel "$1" "$2"
  xdotool click --repeat "${3:-10}" --delay 55 5 >/dev/null 2>&1 || true
}
wheel_up() { # x y repeat
  move_rel "$1" "$2"
  xdotool click --repeat "${3:-10}" --delay 55 4 >/dev/null 2>&1 || true
}
shot() { # name width height
  scrot -o -a "${WX},${WY},${2:-360},${3:-680}" "$OUT/$1.png" >/dev/null 2>&1 || true
}
type_text() { # text
  xdotool type --delay 20 "$1" >/dev/null 2>&1 || true
}
press_key() { # key
  xdotool key "$1" >/dev/null 2>&1 || true
}

stop_app() {
  if [[ -n "$APP_PID" ]] && kill -0 "$APP_PID" 2>/dev/null; then
    kill "$APP_PID" 2>/dev/null || true
    for _ in $(seq 1 20); do
      kill -0 "$APP_PID" 2>/dev/null || break
      sleep 0.1
    done
  fi
  APP_PID=""
  WID=""
}

start_app() { # name [width] [height] [extra app args...]
  local name="$1" width="${2:-360}" height="${3:-680}"
  shift 3 2>/dev/null || shift $#
  stop_app
  local dir="$OUT/sessions/$name"
  rm -rf "$dir"
  mkdir -p "$dir"
  DATA="$dir/data"
  REPORT="$dir/report.json"
  TIPS_FILE_PICKER=fallback "$BIN" \
    --data-dir "$DATA" --report "$REPORT" \
    --main-bounds "$WX,$WY,$width,$height" \
    --no-tray --no-hotkey --no-single-instance "$@" \
    > "$dir/app.log" 2>&1 < /dev/null &
  APP_PID=$!
  local raw=""
  for _ in $(seq 1 60); do
    sleep 0.25
    if ! kill -0 "$APP_PID" 2>/dev/null; then
      echo "app exited early for session $name" >&2
      tail -20 "$dir/app.log" >&2 || true
      return 1
    fi
    if [[ -f "$REPORT" ]]; then
      raw="$(jget "$REPORT" window.raw_handle 2>/dev/null || true)"
      [[ "$raw" == x11:0x* ]] && break
    fi
  done
  [[ "$raw" == x11:0x* ]] || { echo "timed out waiting for $name" >&2; return 1; }
  WID="${raw#x11:}"
  wmctrl -i -a "$WID" >/dev/null 2>&1 || true
  xdotool windowactivate "$WID" >/dev/null 2>&1 || true
  sleep 0.5
}

wait_for() { # db sql expected
  local db="$1" sql="$2" expected="$3" value=""
  for _ in $(seq 1 25); do
    value="$(db_get "$db" "$sql" 2>/dev/null || true)"
    [[ "$value" == "$expected" ]] && return 0
    sleep 0.2
  done
  return 1
}

# --- Build -----------------------------------------------------------------
if [[ "$DO_BUILD" == "1" ]]; then
  if cargo build -p tips-app > "$OUT/build.log" 2>&1; then
    record "build (tips-app)" PASS "cargo build succeeded"
  else
    record "build (tips-app)" FAIL "see $OUT/build.log"
    tail -40 "$OUT/build.log"
    exit 1
  fi
else
  record "build" PASS "--no-build (using existing $BIN)"
fi

# --- Session 1: 360 English settings, labels, wrapped font row -------------
if start_app "s1-settings-360-en" 360 680; then
  click_rel 292 95
  sleep 0.4
  click_rel 300 182
  sleep 0.5
  check_eq "s1 locale switches to English" "$(jget "$REPORT" i18n.locale)" "en"
  shot "01-settings-360-en"
  click_rel 150 564 # "Show debug terminal" label (not just the indicator)
  sleep 0.5
  check_eq "s1 checkbox label click toggles debug terminal" \
    "$(jget "$REPORT" ui.debug_terminal_enabled)" "true"
  shot "02-settings-checkbox-checked"
  wheel_down 180 300 2
  sleep 0.4
  click_rel 56 413
  sleep 0.4
  check_eq "s1 checkbox toggles debug terminal off again" \
    "$(jget "$REPORT" ui.debug_terminal_enabled)" "false"
  wheel_up 180 300 6
  sleep 0.4
  click_rel 283 224 # Theme: System (third button)
  sleep 0.5
  check_eq "s1 theme System persists selection" "$(jget "$REPORT" theme)" "system"
  check_eq "s1 theme System resolves for current appearance" \
    "$(jget "$REPORT" ui.resolved_theme)" "light"
  click_rel 162 224 # Theme: Light
  sleep 0.4
  click_rel 75 324 # "XL 18" wrapped onto the second font-button row
  sleep 0.5
  check_eq "s1 wrapped XL font button is clickable at 360" \
    "$(jget "$REPORT" ui.font_size)" "18"
  shot "03-settings-360-en-font18"
else
  record "s1 launch" FAIL "app failed to start"
fi

# --- Session 2: todos, image dialog, empty state ---------------------------
if start_app "s2-notes-360" 360 680; then
  check_eq "s2 fresh data seeds two notes" \
    "$(db_get "$DATA/tips.db" 'select count(*) from notes')" "2"
  click_rel 190 95 # Todos tab
  sleep 0.4
  click_rel 160 166
  sleep 0.2
  type_text "Buy milk"
  press_key Return
  sleep 0.3
  type_text "Write report"
  click_rel 318 166 # Add button
  sleep 0.4
  type_text "Call mom"
  press_key Return
  sleep 0.6
  check_eq "s2 todo add keeps focus and Enter adds" \
    "$(db_get "$DATA/tips.db" 'select count(*) from todos')" "3"
  click_rel 160 217 # click the first todo title (Call mom)
  sleep 0.5
  check_eq "s2 todo title click toggles completion" \
    "$(db_get "$DATA/tips.db" "select completed from todos where title='Call mom'")" "1"
  shot "04-todos-completed-360"

  click_rel 84 95 # Notes tab
  sleep 0.5
  click_rel 175 449 # Insert image toolbar button
  sleep 0.8
  shot "05-image-dialog-360"
  press_key Escape
  sleep 0.4
  shot "06-image-after-escape-360"
  type_text "ESCFOCUS"
  sleep 1.4
  check_eq "s2 Escape closes dialog and restores editor focus" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where body like '%ESCFOCUS%'")" "1"

  click_rel 175 449
  sleep 0.7
  click_rel 60 120 # click backdrop outside the dialog card
  sleep 0.4
  shot "07-image-after-backdrop-360"
  type_text "BACKDROP"
  sleep 1.4
  check_eq "s2 backdrop click closes dialog and restores editor focus" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where body like '%BACKDROP%'")" "1"

  click_rel 300 408 # Delete
  sleep 0.5
  click_rel 300 408
  sleep 0.5
  check_eq "s2 deleting all notes reaches empty state" \
    "$(db_get "$DATA/tips.db" 'select count(*) from notes')" "0"
  shot "08-notes-empty-360"
else
  record "s2 launch" FAIL "app failed to start"
fi

# --- Session 3: restore syncs live UI + report (incl. prototype settings) --
if start_app "s3-restore" 380 680; then
  python3 - "$DATA/tips.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
for key, value in [
    ("font_size", "16"),
    ("font_family", "serif"),
    ("opacity", "70"),
    ("debug_terminal", "1"),
    ("language", "en"),
    ("theme", "dark"),
    ("pinned", "0"),
    ("snap_enabled", "0"),
]:
    con.execute(
        "insert into settings(key,value) values(?,?) "
        "on conflict(key) do update set value=excluded.value",
        (key, value),
    )
con.commit()
PY
  "$BIN" --data-dir "$DATA" --backup "$DATA/backups/z-uiaudit" >/dev/null 2>&1 || true
  click_rel 292 95
  sleep 0.4
  wheel_down 190 560 10
  sleep 0.5
  shot "09-restore-before"
  click_rel 126 554 # Restore latest backup
  sleep 0.5
  shot "09b-restore-confirm"
  click_rel 304 380 # Confirm in dialog
  sleep 1.6
  check_eq "s3 restore applies theme" "$(jget "$REPORT" theme)" "dark"
  check_eq "s3 restore applies locale" "$(jget "$REPORT" i18n.locale)" "en"
  check_eq "s3 restore applies font size" "$(jget "$REPORT" ui.font_size)" "16"
  check_eq "s3 restore applies font rem size" "$(jget "$REPORT" ui.font_rem_size)" "18"
  check_eq "s3 restore applies font family" "$(jget "$REPORT" ui.font_family)" "serif"
  check_eq "s3 restore applies opacity" "$(jget "$REPORT" ui.opacity_percent)" "70"
  check_eq "s3 restore applies debug terminal" \
    "$(jget "$REPORT" ui.debug_terminal_enabled)" "true"
  check_eq "s3 restore shows debug terminal" \
    "$(jget "$REPORT" ui.debug_terminal_visible)" "true"
  check_eq "s3 restore applies pin state" "$(jget "$REPORT" ui.pinned)" "false"
  check_eq "s3 restore applies auto-snap state" "$(jget "$REPORT" ui.snap_enabled)" "false"
  if [[ "$(jget "$REPORT" backup.restore_runs)" -ge 1 ]]; then
    record "s3 restore counter updated" PASS "restore_runs=$(jget "$REPORT" backup.restore_runs)"
  else
    record "s3 restore counter updated" FAIL "restore_runs=$(jget "$REPORT" backup.restore_runs)"
  fi
  shot "10-restore-synced-360"
else
  record "s3 launch" FAIL "app failed to start"
fi

# --- Session 3b: restore error state stays in confirmation dialog ----------
if start_app "s3b-restore-error" 380 680; then
  click_rel 292 95
  sleep 0.4
  wheel_down 190 560 10
  sleep 0.5
  click_rel 126 554
  sleep 0.5
  click_rel 304 380
  sleep 0.8
  err="$(jget "$REPORT" backup.last_restore_error)"
  if [[ "$err" != "null" && -n "$err" ]]; then
    record "s3b restore error surfaced in dialog" PASS "last_restore_error=$err"
  else
    record "s3b restore error surfaced in dialog" FAIL "last_restore_error=$err"
  fi
  shot "10b-restore-error"
else
  record "s3b launch" FAIL "app failed to start"
fi

# --- Session 3c: quick capture note/todo/draft + pin toggle ----------------
if start_app "s3c-quick" 360 680; then
  before_notes="$(db_get "$DATA/tips.db" 'select count(*) from notes')"
  click_rel 209 42 # header Quick button
  sleep 0.4
  check_eq "s3c quick capture opens" "$(jget "$REPORT" ui.quick_capture_open)" "true"
  shot "10c-quick-capture-note"
  type_text "Quick note"
  press_key shift+Return
  sleep 0.15
  type_text "second line"
  press_key Return
  sleep 0.8
  check_eq "s3c quick note saves title+body and closes" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where title='Quick note' and body='second line'")" "1"
  check_eq "s3c note count increased" \
    "$(db_get "$DATA/tips.db" 'select count(*) from notes')" "$((before_notes + 1))"

  click_rel 209 42
  sleep 0.4
  click_rel 278 210 # Todo tab inside quick capture
  sleep 0.4
  shot "10d-quick-capture-todo"
  type_text "Quick todo"
  press_key Return
  sleep 0.7
  check_eq "s3c quick todo saves" \
    "$(db_get "$DATA/tips.db" "select count(*) from todos where title='Quick todo'")" "1"

  click_rel 209 42
  sleep 0.4
  type_text "Draft kept"
  press_key Escape
  sleep 0.4
  check_eq "s3c Escape closes quick capture" \
    "$(jget "$REPORT" ui.quick_capture_open)" "false"
  click_rel 209 42
  sleep 0.4
  press_key Return
  sleep 0.8
  check_eq "s3c quick capture keeps draft across close/reopen" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where title='Draft kept'")" "1"

  click_rel 266 44 # header Pinned toggle
  sleep 0.6
  check_eq "s3c header pin toggle updates state" "$(jget "$REPORT" ui.pinned)" "false"
  if xprop -id "$WID" _NET_WM_STATE 2>/dev/null | grep -q '_NET_WM_STATE_ABOVE'; then
    record "s3c unpin clears X11 _NET_WM_STATE_ABOVE" FAIL "still above"
  else
    record "s3c unpin clears X11 _NET_WM_STATE_ABOVE" PASS "cleared"
  fi
  click_rel 266 44
  sleep 0.6
  if xprop -id "$WID" _NET_WM_STATE 2>/dev/null | grep -q '_NET_WM_STATE_ABOVE'; then
    record "s3c re-pin restores X11 _NET_WM_STATE_ABOVE" PASS "above set"
  else
    record "s3c re-pin restores X11 _NET_WM_STATE_ABOVE" FAIL "not above"
  fi
else
  record "s3c launch" FAIL "app failed to start"
fi

# --- Session 3d: terminal commands (theme/lang/font/opacity/pin/snap/size) -
if start_app "s3d-terminal" 360 680 --debug-terminal; then
  click_rel 180 648 # terminal input
  sleep 0.3
  for cmd in "theme system" "font serif" "opacity 80" "lang en" "pin off"; do
    type_text "$cmd"
    press_key Return
    sleep 0.45
  done
  check_eq "s3d terminal theme system" "$(jget "$REPORT" theme)" "system"
  check_eq "s3d terminal font serif" "$(jget "$REPORT" ui.font_family)" "serif"
  check_eq "s3d terminal opacity 80" "$(jget "$REPORT" ui.opacity_percent)" "80"
  check_eq "s3d terminal lang en" "$(jget "$REPORT" i18n.locale)" "en"
  check_eq "s3d terminal pin off" "$(jget "$REPORT" ui.pinned)" "false"
  shot "10e-terminal-commands"
  type_text "size 500x560"
  press_key Return
  sleep 0.7
  geom="$(xwininfo -id "$WID" 2>/dev/null | awk '/Width:/ {w=$2} /Height:/ {h=$2} END {print w "x" h}')"
  check_eq "s3d terminal size resizes window" "$geom" "500x560"
  type_text "snap left"
  press_key Return
  sleep 0.7
  xpos="$(xwininfo -id "$WID" 2>/dev/null | awk '/Absolute upper-left X:/ {print $4}')"
  check_eq "s3d terminal snap left docks to screen edge" "$xpos" "0"
  type_text "snap ghost"
  press_key Return
  sleep 0.7
  xpos2="$(xwininfo -id "$WID" 2>/dev/null | awk '/Absolute upper-left X:/ {print $4}')"
  check_eq "s3d terminal snap ghost restores origin" "$xpos2" "$WX"
  type_text "status"
  press_key Return
  sleep 0.4
  if [[ "$(jget "$REPORT" ui.terminal_commands)" -ge 9 ]]; then
    record "s3d terminal command counter" PASS "commands=$(jget "$REPORT" ui.terminal_commands)"
  else
    record "s3d terminal command counter" FAIL "commands=$(jget "$REPORT" ui.terminal_commands)"
  fi
  shot "10f-terminal-final"
else
  record "s3d launch" FAIL "app failed to start"
fi

# --- Session 4: closing window flushes pending autosave --------------------
if start_app "s4-close-flush" 380 680; then
  click_rel 190 397 # selected note title input
  sleep 0.2
  type_text "CLOSEFLUSH"
  wmctrl -i -c "$WID" >/dev/null 2>&1 || true
  for _ in $(seq 1 30); do
    kill -0 "$APP_PID" 2>/dev/null || break
    sleep 0.1
  done
  if kill -0 "$APP_PID" 2>/dev/null; then
    record "s4 window close exits app" FAIL "process still running"
  else
    record "s4 window close exits app" PASS "exited"
  fi
  APP_PID=""
  WID=""
  sleep 0.3
  check_eq "s4 close flushes pending autosave" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where title like '%CLOSEFLUSH%'")" "1"
else
  record "s4 launch" FAIL "app failed to start"
fi

# --- Session 5: keyboard focus for tabs and note cards ---------------------
if start_app "s5-keyboard-tabs" 360 680; then
  # Tab order from a fresh window: Quick, Pin, language, Notes, Todos, ...
  for _ in 1 2 3 4 5; do
    press_key Tab
    sleep 0.15
  done
  sleep 0.15
  shot "11-keyboard-focus-todos-tab"
  press_key Return
  sleep 0.5
  check_eq "s5 keyboard activates Todos tab" \
    "$(jget "$REPORT" ui.active_tab)" "todos"
  shot "12-keyboard-todos-active"
else
  record "s5 launch" FAIL "app failed to start"
fi

if start_app "s5-keyboard-cards" 360 680; then
  # Fresh order: Quick, Pin, language, Notes, Todos, Settings, New, card 1, card 2.
  for _ in 1 2 3 4 5 6 7 8 9; do
    press_key Tab
    sleep 0.12
  done
  shot "13-keyboard-focus-note-card"
  press_key Return
  sleep 0.5
  press_key Tab
  sleep 0.25
  type_text "KEYB"
  sleep 1.4
  check_eq "s5 keyboard selects second note card" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where title like '%KEYB%' and title like '%Welcome to Tips%'")" "1"
  shot "14-keyboard-card-selected"
else
  record "s5-card launch" FAIL "app failed to start"
fi

stop_app
printf '\n[SUMMARY] PASS=%d FAIL=%d (output: %s)\n' "$PASS" "$FAIL" "$OUT" | tee -a "$SUMMARY"
[[ "$FAIL" -eq 0 ]]

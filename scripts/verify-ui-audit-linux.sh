#!/usr/bin/env bash
# Focused UI interaction audit harness (Linux X11 + xfwm4).
#
# Covers the interaction defects fixed in the UI self-audit and the v2
# pinnable action bars:
#   1. 360px English settings: font buttons remain clickable; checkbox labels
#      are clickable and checked checkboxes render their check icon.
#   2. Todos: in the v3 prototype the title text is non-interactive and the
#      checkbox button toggles completion; Add keeps input focus; checked
#      state renders the icon.
#   3. 360px image dialog: fits the content area, Escape / backdrop dismiss it
#      and return keyboard focus to the editor.
#   4. Empty notes state: single empty prompt without duplicated list/editor copy.
#   5. Restore sync: restoring a backup refreshes theme/locale/font/opacity/
#      debug-terminal/schedule in the live UI and report.
#   6. Window close: pending autosave is flushed before exit.
#   7. Keyboard focus: Tab reaches tabs and note cards; Enter/Space activates;
#      arrow keys move card focus/selection; focus rings are visible.
#   8. v2 action bars: single header pin with pinned/unpinned states, pin
#      state/type descriptions, overflow menu open/close (Esc + backdrop),
#      pin-to-bar toggle with persistence, live capacity (380=2, 700=3),
#      format/bold markdown insert, todo copy/delete, settings action scroll,
#      header minimize + IPC wake.
#
# Screenshots/logs/reports go to --out (default mvp-output/ui-audit).
#
# Requirements: X display (1364x1024, WM=xfwm4), xdotool, wmctrl, scrot,
# python3 (sqlite3 module), xclip.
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

# --- Session 1: 360 English settings, labels, font buttons ----------------
if start_app "s1-settings-360-en" 360 680; then
  click_rel 283 43 # Settings header button (v3: settings is a header action)
  sleep 0.4
  click_rel 282 286 # English (v3 settings language segment)
  sleep 0.5
  check_eq "s1 locale switches to English" "$(jget "$REPORT" i18n.locale)" "en"
  shot "01-settings-360-en"
  click_rel 269 87 # settings action bar "..." (v3 settings subhead)
  sleep 0.4
  click_rel 160 325 # Window & terminal action (English menu row; v3)
  sleep 0.8
  click_rel 296 377 # switch-debug toggle (v3 developer row)
  sleep 0.5
  check_eq "s1 debug terminal switch toggles on at 360" \
    "$(jget "$REPORT" ui.debug_terminal_enabled)" "true"
  shot "02-settings-checkbox-checked"
  # The opened terminal panel shrinks the settings viewport; close it via the
  # terminal's own "close" command (also covered by checkbox-off in verify-mvp).
  click_rel 180 648
  sleep 0.2
  type_text "close"
  press_key Return
  sleep 0.7
  check_eq "s1 terminal close command disables debug terminal" \
    "$(jget "$REPORT" ui.debug_terminal_enabled)" "false"
  click_rel 269 87 # settings action bar "..."
  sleep 0.4
  click_rel 160 190 # Appearance & theme action -> scroll back to top card
  sleep 0.8
  click_rel 280 177 # Theme: System (third tile)
  sleep 0.5
  check_eq "s1 theme System persists selection" "$(jget "$REPORT" theme)" "system"
  check_eq "s1 theme System resolves for current appearance" \
    "$(jget "$REPORT" ui.resolved_theme)" "light"
  click_rel 80 177 # Theme: Light
  sleep 0.4
  click_rel 270 477 # Body size slider (v3): 14 px -> 18 px
  sleep 0.5
  check_eq "s1 font size 18 slider is reachable at 360" \
    "$(jget "$REPORT" ui.font_size)" "18"
  shot "03-settings-360-en-font18"
else
  record "s1 launch" FAIL "app failed to start"
fi

# --- Session 2: todos, image dialog, empty state ---------------------------
if start_app "s2-notes-360" 360 680; then
  check_eq "s2 fresh data seeds two notes" \
    "$(db_get "$DATA/tips.db" 'select count(*) from notes')" "2"
  click_rel 252 82 # Todos tab (v3 360 tab track)
  sleep 0.4
  click_rel 170 228 # Todo quick-add input (v3)
  sleep 0.2
  type_text "Buy milk"
  press_key Return
  sleep 0.3
  type_text "Write report"
  click_rel 305 227 # Add button (v3 quick-add send)
  sleep 0.4
  type_text "Call mom"
  press_key Return
  sleep 0.6
  check_eq "s2 todo add keeps focus and Enter adds" \
    "$(db_get "$DATA/tips.db" 'select count(*) from todos')" "3"
  # v3 prototype: only `.todo-check` (and the todo action menu) toggles
  # completion; `.todo-text` is non-interactive.
  click_rel 110 315 # click the first todo title area (Call mom; v3 row)
  sleep 0.5
  check_eq "s2 todo title click stays non-interactive in v3" \
    "$(db_get "$DATA/tips.db" "select completed from todos where title='Call mom'")" "0"
  click_rel 57 315 # click the first todo checkbox (v3 row)
  sleep 0.5
  check_eq "s2 todo checkbox click toggles completion" \
    "$(db_get "$DATA/tips.db" "select completed from todos where title='Call mom'")" "1"
  shot "04-todos-completed-360"

  click_rel 108 82 # Notes tab (v3)
  sleep 0.5
  click_rel 170 180 # open first note card -> editor subpage (v3)
  sleep 0.5
  click_rel 313 87 # Editor action bar "..." (image lives in overflow; v3)
  sleep 0.4
  click_rel 170 288 # Insert image row (zh editor menu; v3)
  sleep 0.8
  shot "05-image-dialog-360"
  press_key Escape
  sleep 0.4
  shot "06-image-after-escape-360"
  type_text "ESCFOCUS"
  sleep 1.4
  check_eq "s2 Escape closes dialog and restores editor focus" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where body like '%ESCFOCUS%'")" "1"

  click_rel 313 87
  sleep 0.4
  click_rel 170 288
  sleep 0.7
  click_rel 30 120 # click backdrop outside the dialog card
  sleep 0.4
  shot "07-image-after-backdrop-360"
  type_text "BACKDROP"
  sleep 1.4
  check_eq "s2 backdrop click closes dialog and restores editor focus" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where body like '%BACKDROP%'")" "1"

  # v3 delete returns to the notes list, so re-open the remaining card.
  click_rel 313 87 # Editor action bar "..."
  sleep 0.4
  click_rel 170 380 # Delete note row
  sleep 0.6
  click_rel 170 180 # open remaining note card
  sleep 0.5
  click_rel 313 87
  sleep 0.4
  click_rel 170 380
  sleep 0.6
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
  click_rel 303 43 # Settings header button (v3)
  sleep 0.4
  click_rel 289 87 # Settings action bar "..." (v3 settings subhead)
  sleep 0.4
  click_rel 170 340 # Data & backup action (zh menu row; scrolls data card into view)
  sleep 0.7
  shot "09-restore-before"
  click_rel 120 392 # Restore latest backup (v3 data card)
  sleep 0.5
  shot "09b-restore-confirm"
  click_rel 305 388 # Confirm in dialog (v3)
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
  shot "10-restore-synced-380"
else
  record "s3 launch" FAIL "app failed to start"
fi

# --- Session 3b: restore error state stays in confirmation dialog ----------
if start_app "s3b-restore-error" 380 680; then
  click_rel 303 43
  sleep 0.4
  click_rel 289 87
  sleep 0.4
  click_rel 170 340
  sleep 0.7
  click_rel 120 392
  sleep 0.5
  click_rel 305 388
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
  click_rel 315 43 # Header action bar "..." (v3 at 360)
  sleep 0.4
  click_rel 160 325 # Quick capture row (zh header menu; v3)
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

  click_rel 315 43
  sleep 0.4
  click_rel 160 325
  sleep 0.4
  click_rel 295 211 # Todo tab inside quick capture (v3 overlay)
  sleep 0.4
  shot "10d-quick-capture-todo"
  type_text "Quick todo"
  press_key Return
  sleep 0.7
  check_eq "s3c quick todo saves" \
    "$(db_get "$DATA/tips.db" "select count(*) from todos where title='Quick todo'")" "1"

  click_rel 315 43
  sleep 0.4
  click_rel 160 325
  sleep 0.4
  type_text "Draft kept"
  press_key Escape
  sleep 0.4
  check_eq "s3c Escape closes quick capture" \
    "$(jget "$REPORT" ui.quick_capture_open)" "false"
  click_rel 315 43
  sleep 0.4
  click_rel 160 325
  sleep 0.4
  press_key Return
  sleep 0.8
  check_eq "s3c quick capture keeps draft across close/reopen" \
    "$(db_get "$DATA/tips.db" "select count(*) from notes where title='Draft kept'")" "1"

  click_rel 251 43 # Header pin (v3 at 360)
  sleep 0.6
  check_eq "s3c header pin toggle updates state" "$(jget "$REPORT" ui.pinned)" "false"
  if xprop -id "$WID" _NET_WM_STATE 2>/dev/null | grep -q '_NET_WM_STATE_ABOVE'; then
    record "s3c unpin clears X11 _NET_WM_STATE_ABOVE" FAIL "still above"
  else
    record "s3c unpin clears X11 _NET_WM_STATE_ABOVE" PASS "cleared"
  fi
  click_rel 251 43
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
  click_rel 180 180 # open first note card -> editor subpage (v3)
  sleep 0.5
  click_rel 170 152 # editor title input (v3)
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
  # v3 Tab order on the notes list: Notes tab, Todos tab, search input, cards.
  for _ in 1 2; do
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
  press_key shift+Tab
  sleep 0.2
  press_key space
  sleep 0.5
  check_eq "s5 keyboard Space activates Notes tab" \
    "$(jget "$REPORT" ui.active_tab)" "notes"
else
  record "s5 launch" FAIL "app failed to start"
fi

if start_app "s5-keyboard-cards" 360 680; then
  # Fresh v3 order: Notes tab, Todos tab, Search, card 1, card 2.
  for _ in 1 2 3 4; do
    press_key Tab
    sleep 0.12
  done
  press_key Down
  sleep 0.25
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

# --- Session 6: v2 pinnable action bars (380) ------------------------------
if start_app "s6-action-bars" 380 680; then
  sleep 0.4
  defaults_ok="$(python3 - "$REPORT" <<'PY'
import json, sys
ui = json.load(open(sys.argv[1]))["ui"]
expected = {
    "header": ["pin", "settings", "minimize"],
    "main": ["new-note", "new-todo", "quick", "search"],
    "editor": ["edit", "preview", "delete"],
    "editorFormat": ["bold", "list", "image"],
    "todo": ["copy", "delete"],
    "settings": ["appearance", "shortcut", "data"],
}
print("true" if ui["pinned_actions"] == expected else json.dumps(ui["pinned_actions"]))
PY
)"
  check_eq "s6 default pinned actions cover all six bars" "$defaults_ok" "true"
  check_eq "s6 action bar capacity at 380" "$(jget "$REPORT" ui.action_bar_capacity)" "2"

  # Search field filters notes and keeps editor in sync.
  click_rel 140 120
  sleep 0.2
  type_text "Welcome"
  sleep 0.6
  check_eq "s6 note search records query" "$(jget "$REPORT" ui.note_search_query)" "Welcome"
  check_eq "s6 note search filters visible notes" "$(jget "$REPORT" ui.visible_note_count)" "1"
  shot "15-search-filter-380"
  press_key ctrl+a
  press_key BackSpace
  sleep 0.6
  check_eq "s6 clearing search restores all notes" "$(jget "$REPORT" ui.visible_note_count)" "2"

  # Header: single pin, pinned/unpinned visuals + tooltip evidence.
  check_eq "s6 header pin starts pinned" "$(jget "$REPORT" ui.pinned)" "true"
  shot "16-header-pin-pinned-380"
  click_rel 271 43 # header pin (v3 at 380)
  sleep 0.5
  check_eq "s6 header pin click toggles state" "$(jget "$REPORT" ui.pinned)" "false"
  if xprop -id "$WID" _NET_WM_STATE 2>/dev/null | grep -q '_NET_WM_STATE_ABOVE'; then
    record "s6 header unpin clears X11 above state" FAIL "still above"
  else
    record "s6 header unpin clears X11 above state" PASS "cleared"
  fi
  shot "17-header-pin-unpinned-380"
  move_rel 271 43
  sleep 1.2
  shot "17b-header-pin-unpinned-hover-380"
  click_rel 271 43
  sleep 0.5
  check_eq "s6 header pin re-pins" "$(jget "$REPORT" ui.pinned)" "true"
  move_rel 271 43
  sleep 1.2
  shot "17c-header-pin-pinned-hover-380"

  # Header overflow menu: open, pin quick, unpin quick, Esc.
  move_rel 300 600
  sleep 0.2
  click_rel 335 43 # header action bar "..." (v3)
  sleep 0.4
  check_eq "s6 header action menu opens" "$(jget "$REPORT" ui.action_menu_open)" "header"
  shot "18-header-menu-380"
  click_rel 343 331 # pin toggle on Quick capture row (v3 zh header menu)
  sleep 0.5
  check_eq "s6 pin quick in header menu pins it first" \
    "$(jget "$REPORT" ui.pinned_actions.header.0)" "quick"
  check_eq "s6 pin toggle keeps menu open" "$(jget "$REPORT" ui.action_menu_open)" "header"
  check_contains "s6 pinned actions persisted to DB" \
    "$(db_get "$DATA/tips.db" "select value from settings where key='pinned_actions'")" '"header":["quick"'
  shot "19-header-menu-quick-pinned-380"
  click_rel 343 331
  sleep 0.5
  check_eq "s6 unpin quick restores header pins" \
    "$(jget "$REPORT" ui.pinned_actions.header.0)" "pin"
  click_rel 180 620 # backdrop closes menu
  sleep 0.4
  check_eq "s6 header menu closes on backdrop" "$(jget "$REPORT" ui.action_menu_open)" "null"
  click_rel 335 43
  sleep 0.4
  press_key Escape
  sleep 0.4
  check_eq "s6 action menu closes on Escape" "$(jget "$REPORT" ui.action_menu_open)" "null"

  # Main menu: new note executes and closes menu.
  click_rel 329 120 # main action bar "..." (v3)
  sleep 0.4
  check_eq "s6 main action menu opens" "$(jget "$REPORT" ui.action_menu_open)" "main"
  shot "20-main-menu-380"
  click_rel 170 220 # New note row (v3 zh main menu)
  sleep 0.7
  check_eq "s6 main new-note action creates a note" \
    "$(db_get "$DATA/tips.db" 'select count(*) from notes')" "3"
  check_eq "s6 main action closes menu" "$(jget "$REPORT" ui.action_menu_open)" "null"

  # Editor menu: delete the newly created note.
  click_rel 333 87 # editor action bar "..." (v3 editor subhead)
  sleep 0.4
  check_eq "s6 editor action menu opens" "$(jget "$REPORT" ui.action_menu_open)" "editor"
  shot "21-editor-menu-380"
  click_rel 160 380 # Delete note row (v3 zh editor menu)
  sleep 0.6
  check_eq "s6 editor delete action removes note" \
    "$(db_get "$DATA/tips.db" 'select count(*) from notes')" "2"

  # Escape closes the menu even when the editor textarea owned focus.
  click_rel 180 180 # open first note card -> editor subpage
  sleep 0.5
  click_rel 170 280 # focus editor body
  sleep 0.3
  click_rel 333 87
  sleep 0.4
  check_eq "s6 editor menu opens while editor focused" "$(jget "$REPORT" ui.action_menu_open)" "editor"
  press_key Escape
  sleep 0.4
  check_eq "s6 Escape closes menu when editor had focus" "$(jget "$REPORT" ui.action_menu_open)" "null"

  # Format toolbar: bold markdown insert + pin italic (kept for restart).
  click_rel 326 228 # format action bar "..." (v3)
  sleep 0.4
  check_eq "s6 format action menu opens" "$(jget "$REPORT" ui.action_menu_open)" "editorFormat"
  shot "22-format-menu-380"
  click_rel 170 140 # Bold row (v3 zh format menu)
  sleep 1.2
  check_eq "s6 format bold action counted" "$(jget "$REPORT" ui.format_actions)" "1"
  check_eq "s6 format last action recorded" "$(jget "$REPORT" ui.last_format_action)" "bold"
  check_contains "s6 format bold writes markdown to DB" \
    "$(db_get "$DATA/tips.db" "select body from notes where id=(select id from notes order by updated_at desc, id desc limit 1)")" "**bold**"
  shot "23-format-bold-applied-380"
  click_rel 326 228
  sleep 0.4
  click_rel 334 205 # pin toggle on Italic row (v3 zh format menu)
  sleep 0.5
  check_eq "s6 pin italic moves it to front of format bar" \
    "$(jget "$REPORT" ui.pinned_actions.editorFormat.0)" "italic"
  check_eq "s6 format pin keeps menu open" "$(jget "$REPORT" ui.action_menu_open)" "editorFormat"
  shot "24-format-menu-italic-pinned-380"
  press_key Escape
  sleep 0.4

  # Todo actions: copy to clipboard and delete from row.
  click_rel 45 87 # editor back button -> notes list (v3 subpage has no tabs)
  sleep 0.5
  click_rel 265 82 # Todos tab (v3)
  sleep 0.4
  click_rel 170 228 # Todo quick-add input (v3)
  sleep 0.2
  type_text "V2 todo"
  press_key Return
  sleep 0.5
  check_eq "s6 todo created for action test" \
    "$(db_get "$DATA/tips.db" "select count(*) from todos where title='V2 todo'")" "1"
  click_rel 320 317 # todo row action bar "..." (v3)
  sleep 0.4
  check_eq "s6 todo action menu opens" "$(jget "$REPORT" ui.action_menu_open)" "todo"
  shot "25-todo-menu-380"
  click_rel 170 468 # Copy text row (v3 zh todo menu)
  sleep 0.4
  clip="$(xclip -o -selection clipboard 2>/dev/null || true)"
  check_eq "s6 todo copy action writes clipboard" "$clip" "V2 todo"
  check_eq "s6 todo action closes menu" "$(jget "$REPORT" ui.action_menu_open)" "null"
  click_rel 289 317 # inline delete button (v3 todo row)
  sleep 0.5
  check_eq "s6 todo delete button removes todo" \
    "$(db_get "$DATA/tips.db" 'select count(*) from todos')" "0"

  # Settings actions: pin export (kept for restart), scroll, restore dialog.
  click_rel 303 43 # Settings header button (v3)
  sleep 0.4
  click_rel 289 87 # settings action bar "..." (v3 subhead)
  sleep 0.4
  check_eq "s6 settings action menu opens" "$(jget "$REPORT" ui.action_menu_open)" "settings"
  shot "26-settings-menu-380"
  click_rel 300 466 # pin toggle on Export row (v3 zh settings menu)
  sleep 0.5
  check_eq "s6 pin export moves it to front of settings bar" \
    "$(jget "$REPORT" ui.pinned_actions.settings.0)" "export"
  check_eq "s6 settings pin keeps menu open" "$(jget "$REPORT" ui.action_menu_open)" "settings"
  press_key Escape
  sleep 0.4
  click_rel 289 87
  sleep 0.4
  click_rel 170 290 # Window & terminal row -> scroll to preferences
  sleep 0.8
  shot "27-settings-scrolled-window-380"
  click_rel 289 87
  sleep 0.4
  click_rel 170 340 # Data & backup row -> scroll to data card
  sleep 0.8
  shot "28-settings-scrolled-data-380"
  click_rel 289 87
  sleep 0.4
  click_rel 170 390 # Restore from backup row -> opens dialog
  sleep 0.6
  shot "29-restore-dialog-from-action-380"
  press_key Escape
  sleep 0.4
  check_contains "s6 pinned actions DB includes italic and export" \
    "$(db_get "$DATA/tips.db" "select value from settings where key='pinned_actions'")" '"italic"'
  check_contains "s6 pinned actions DB includes export" \
    "$(db_get "$DATA/tips.db" "select value from settings where key='pinned_actions'")" '"export"'
else
  record "s6 launch" FAIL "app failed to start"
fi

# --- Session 6b: persistence + 700px capacity + minimize/IPC wake ----------
if [[ -n "$DATA" && -f "$DATA/tips.db" ]]; then
  S6_DATA="$DATA"
  stop_app
  S6B_DIR="$OUT/sessions/s6b-700"
  mkdir -p "$S6B_DIR"
  REPORT="$S6B_DIR/report.json"
  DATA="$S6_DATA"
  TIPS_FILE_PICKER=fallback "$BIN" \
    --data-dir "$DATA" --report "$REPORT" \
    --main-bounds "$WX,$WY,700,680" \
    --no-tray --no-hotkey \
    > "$S6B_DIR/app.log" 2>&1 < /dev/null &
  APP_PID=$!
  RAW6=""
  for _ in $(seq 1 60); do
    sleep 0.25
    [[ -f "$REPORT" ]] && RAW6="$(jget "$REPORT" window.raw_handle 2>/dev/null || true)"
    [[ "$RAW6" == x11:0x* ]] && break
  done
  if [[ "$RAW6" == x11:0x* ]]; then
    WID="${RAW6#x11:}"
    wmctrl -i -a "$WID" >/dev/null 2>&1 || true
    xdotool windowactivate "$WID" >/dev/null 2>&1 || true
    sleep 0.9
    check_eq "s6b reopened pinned italic persisted" \
      "$(jget "$REPORT" ui.pinned_actions.editorFormat.0)" "italic"
    check_eq "s6b reopened pinned export persisted" \
      "$(jget "$REPORT" ui.pinned_actions.settings.0)" "export"
    check_eq "s6b action bar capacity at 700" "$(jget "$REPORT" ui.action_bar_capacity)" "3"
    shot "30-actions-700-cap3" 700 680
    # Live capacity change when the window narrows back to 380.
    wmctrl -i -r "$WID" -e "0,$WX,$WY,380,680" >/dev/null 2>&1 || true
    sleep 0.8
    cap_narrow="$(jget "$REPORT" ui.action_bar_capacity)"
    if [[ "$cap_narrow" == "2" ]]; then
      record "s6b capacity updates live on width change" PASS "700->380 capacity 3->2"
    else
      record "s6b capacity updates live on width change" FAIL "capacity=$cap_narrow"
    fi
    shot "31-actions-380-resized-cap2" 380 680
    wmctrl -i -r "$WID" -e "0,$WX,$WY,700,680" >/dev/null 2>&1 || true
    sleep 0.8
    # Minimize from the header bar (visible at capacity 3) and wake via IPC.
    click_rel 623 44
    sleep 0.7
    check_eq "s6b header minimize action runs" "$(jget "$REPORT" ui.minimize_events)" "1"
    map_state="$(xwininfo -id "$WID" 2>/dev/null | awk '/Map State:/ {print $3}')"
    if [[ "$map_state" == "IsUnMapped" ]]; then
      record "s6b minimize unmaps window" PASS "Map State=IsUnMapped"
    else
      record "s6b minimize unmaps window" FAIL "Map State=$map_state"
    fi
    wake_before="$(jget "$REPORT" instance.wake_requests 2>/dev/null || echo 0)"
    timeout 10 "$BIN" --data-dir "$DATA" --no-tray --no-hotkey > "$S6B_DIR/dup.log" 2>&1 || true
    wake_after="$wake_before"
    for _ in $(seq 1 25); do
      sleep 0.25
      wake_after="$(jget "$REPORT" instance.wake_requests 2>/dev/null || echo 0)"
      [[ "${wake_after:-0}" -gt "${wake_before:-0}" ]] && break
    done
    sleep 0.5
    map_state2="$(xwininfo -id "$WID" 2>/dev/null | awk '/Map State:/ {print $3}')"
    if [[ "$map_state2" == "IsViewable" && "${wake_after:-0}" -gt "${wake_before:-0}" ]]; then
      record "s6b IPC wake restores minimized window" PASS "wake_requests $wake_before -> $wake_after, IsViewable"
    else
      record "s6b IPC wake restores minimized window" FAIL "Map State=$map_state2 wake=$wake_before->$wake_after"
    fi
    shot "32-restored-from-minimize-700" 700 680
  else
    record "s6b launch" FAIL "app failed to start; see $S6B_DIR/app.log"
  fi
else
  record "s6b persistence launch" FAIL "s6 did not produce a data dir"
fi

stop_app
printf '\n[SUMMARY] PASS=%d FAIL=%d (output: %s)\n' "$PASS" "$FAIL" "$OUT" | tee -a "$SUMMARY"
[[ "$FAIL" -eq 0 ]]

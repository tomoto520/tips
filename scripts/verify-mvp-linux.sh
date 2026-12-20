#!/usr/bin/env bash
# MVP Linux UI verification harness.
#
# Launches the real app on the current X display, drives the MVP UI with
# xdotool (notes CRUD/autosave, markdown preview + rfd/fallback image insert,
# orphan image cleanup, todos, language/theme/hotkey settings, startup
# recovery) and verifies SQLite state and the JSON report. Also exercises the
# single-instance guard + IPC wake, backup/export/restore/scheduled-backup/
# autostart CLIs and a HiDPI 2x smoke run.
# Raw logs, reports and screenshots go to --out.
#
# Requirements: X display (1364x1024, WM=xfwm4), xdotool, xwininfo, scrot,
# python3, sqlite3 (python sqlite3 module is sufficient).
#
# Usage:
#   scripts/verify-mvp-linux.sh [--out DIR] [--no-build]
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

OUT="$ROOT/mvp-output/linux"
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
mkdir -p "$OUT"
SUMMARY="$OUT/summary.txt"
: > "$SUMMARY"
PASS=0
FAIL=0
APP_PID=""

cleanup() {
  if [[ -n "$APP_PID" ]] && kill -0 "$APP_PID" 2>/dev/null; then
    kill "$APP_PID" 2>/dev/null || true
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

# UI coordinates are relative to the main window origin.
WX=100
WY=100
click_rel() { # x y
  xdotool mousemove "$((WX + $1))" "$((WY + $2))" click 1 >/dev/null 2>&1 || true
}
shot() { # name
  scrot -o -a "${WX},${WY},380,680" "$OUT/$1.png" >/dev/null 2>&1 || true
}

wait_ready() { # report_path
  local report="$1"
  for _ in $(seq 1 60); do
    sleep 0.5
    if ! kill -0 "$APP_PID" 2>/dev/null; then
      return 1
    fi
    if [[ -f "$report" ]]; then
      local raw
      raw="$(jget "$report" window.raw_handle 2>/dev/null || true)"
      if [[ "$raw" == x11:0x* ]]; then
        return 0
      fi
    fi
  done
  return 1
}

# --- Build + tests ---------------------------------------------------------
if [[ "$DO_BUILD" == "1" ]]; then
  if cargo build -p tips-app > "$OUT/build.log" 2>&1; then
    record "build (tips-app default gpui-component UI)" PASS "cargo build succeeded"
  else
    record "build (tips-app)" FAIL "see $OUT/build.log"
    tail -40 "$OUT/build.log"
    exit 1
  fi
else
  record "build" PASS "--no-build (using existing $BIN)"
fi

if cargo test -p tips-core > "$OUT/core-tests.log" 2>&1; then
  CORE_RESULT="$(grep -E '^test result:' "$OUT/core-tests.log" | head -1)"
  record "core tests (SQLite migrations/CRUD/settings, snap, i18n)" PASS "$CORE_RESULT"
else
  record "core tests" FAIL "see $OUT/core-tests.log"
fi
if cargo test -p tips-app > "$OUT/app-tests.log" 2>&1; then
  APP_RESULT="$(grep -E '^test result:' "$OUT/app-tests.log" | head -1)"
  record "app tests (picker/images, backup/restore/schedule, autostart, single-instance IPC)" PASS "$APP_RESULT"
else
  record "app tests" FAIL "see $OUT/app-tests.log"
fi

# --- Test fixture image ----------------------------------------------------
TEST_IMG="$OUT/test-image.png"
printf '%s' 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=' | base64 -d > "$TEST_IMG"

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

DB="$OUT/data/tips.db"
q() { python3 - "$DB" "$1" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
row = con.execute(sys.argv[2]).fetchone()
print("" if row is None else "|".join("" if v is None else str(v) for v in row))
PY
}

# --- First launch ----------------------------------------------------------
pkill -x tips-app 2>/dev/null || true
sleep 0.5
REPORT="$OUT/report.json"
setsid "$BIN" \
  --data-dir "$OUT/data" \
  --report "$REPORT" \
  --no-tray \
  > "$OUT/app.log" 2>&1 < /dev/null &
APP_PID=$!
if ! wait_ready "$REPORT"; then
  record "app startup" FAIL "see $OUT/app.log"
  tail -30 "$OUT/app.log"
  exit 1
fi
sleep 2.2
shot "01-startup"

# --- Notes: new + type + autosave -----------------------------------------
click_rel 265 120   # New note (main action bar; v3 header 42 + tabs 34)
sleep 0.5
click_rel 170 152   # v3 editor title input
sleep 0.2
xdotool type --delay 25 "MVP Test Note"
sleep 0.3
click_rel 170 280   # editor body (v3: title y~130, body y~240+)
sleep 0.3
xdotool type --delay 15 "Hello **world** from MVP"
sleep 1.3
NOTE_TITLE="$(q "SELECT title FROM notes WHERE id=3")"
NOTE_BODY="$(q "SELECT body FROM notes WHERE id=3")"
if [[ "$NOTE_TITLE" == "MVP Test Note" && "$NOTE_BODY" == "Hello **world** from MVP" ]]; then
  record "notes: create + edit + autosave" PASS "note id=3 persisted with title/body after debounce"
else
  record "notes: create + edit + autosave" FAIL "id3 title='$NOTE_TITLE' body='$NOTE_BODY'"
fi

# --- Notes: list selection + edit existing note ---------------------------
click_rel 45 87     # v3 editor back button -> notes list
sleep 0.5
click_rel 180 180   # first card (pinned SQLite FTS5 check; v3 compact card)
sleep 0.5
click_rel 170 280   # editor body (v3: title y~130, body y~240+)
sleep 0.25
xdotool type --delay 15 " edited"
sleep 1.3
WELCOME_BODY="$(q "SELECT body FROM notes WHERE id=2")"
if [[ "$WELCOME_BODY" == *"edited"* ]]; then
  record "notes: select from list + edit existing" PASS "note id=2 updated from list selection"
else
  record "notes: select from list + edit existing" FAIL "id2 body='$WELCOME_BODY'"
fi

# The pinned note stays first; select the MVP note again (second card)
# and confirm routing by typing.
click_rel 45 87     # v3 editor back button -> notes list
sleep 0.5
click_rel 180 300   # second card (MVP Test Note; v3 compact card)
sleep 0.5
click_rel 170 280   # editor body (v3: title y~130, body y~240+)
sleep 0.25
xdotool type --delay 15 " +list"
sleep 1.3
ROUTED_BODY="$(q "SELECT body FROM notes WHERE id=3")"
if [[ "$ROUTED_BODY" == *"+list"* ]]; then
  record "notes: switch back to note via list" PASS "subsequent edit routed to note id=3"
else
  record "notes: switch back to note via list" FAIL "id3 body='$ROUTED_BODY'"
fi

# --- Markdown preview ------------------------------------------------------
click_rel 301 87    # Preview (v3 editor subhead action bar)
sleep 0.7
shot "02-markdown-preview"
if kill -0 "$APP_PID" 2>/dev/null; then
  record "markdown preview mode" PASS "switched to preview without error (screenshot 02-markdown-preview.png)"
else
  record "markdown preview mode" FAIL "app exited"
fi

# --- Image insert dialog ---------------------------------------------------
click_rel 269 87    # Edit (v3 editor subhead action bar)
sleep 0.3
click_rel 333 87    # editor action bar "..." (v3 editor subhead)
sleep 0.4
click_rel 160 288   # Insert image row (zh; v3 action menu)
sleep 1.0
shot "03-image-dialog"
xdotool type --delay 10 "$TEST_IMG"
sleep 0.2
click_rel 190 380   # alt input (v3 centered dialog)
sleep 0.2
xdotool type --delay 15 "demo alt"
sleep 0.2
click_rel 316 417   # Insert (v3 dialog primary button)
sleep 1.2
IMG_ROW="$(q "SELECT count(*) FROM notes WHERE id=3 AND body LIKE '%![demo alt](images/%'")"
IMG_COPY="$(ls "$OUT/data/images" 2>/dev/null | wc -l | tr -d ' ')"
if [[ "$IMG_ROW" == "1" && "$IMG_COPY" -ge 1 ]]; then
  record "image insert (copy + markdown)" PASS "copied $IMG_COPY file(s) to data/images and appended markdown"
else
  record "image insert (copy + markdown)" FAIL "markdown rows=$IMG_ROW copied=$IMG_COPY"
fi
PICKER_OK="$(python3 - "$REPORT" <<'PY'
import json, sys
im = json.load(open(sys.argv[1]))["images"]
ok = (
    im["picker_attempts"] >= 1
    and im["picker_fallback"] >= 1
    and im["last_picker_result"] in ("fallback", "imported-fallback")
)
print("true" if ok else "false")
PY
)"
PICKER_STATE="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["images"])' "$REPORT")"
if [[ "$PICKER_OK" == "true" ]]; then
  record "image picker: rfd attempted, fallback path dialog used" PASS "$PICKER_STATE"
else
  record "image picker fallback" FAIL "$PICKER_STATE"
fi
INSERTED_IMAGE="$(python3 - "$DB" <<'PY'
import re, sqlite3, sys
body = sqlite3.connect(sys.argv[1]).execute("SELECT body FROM notes WHERE id=3").fetchone()[0]
match = re.search(r'!\[[^\]]*\]\((images/[^)]+)\)', body)
print(match.group(1) if match else "")
PY
)"
click_rel 301 87    # Preview (v3 editor subhead action bar) again to render the image
sleep 0.7
shot "04-preview-with-image"
click_rel 269 87    # back to Edit
sleep 0.3
click_rel 45 87     # v3 editor back button -> notes list (tabs are hidden in editor subpage)
sleep 0.4

# --- Todos -----------------------------------------------------------------
click_rel 267 82    # Todos tab (v3 tabs)
sleep 0.5
click_rel 170 232   # todo input (v3 quick-add row)
sleep 0.2
xdotool type --delay 15 "Buy milk"
xdotool key Return
sleep 0.4
xdotool type --delay 15 "Write report"
xdotool key Return
sleep 0.5
TODO_COUNT="$(q "SELECT count(*) FROM todos")"
if [[ "$TODO_COUNT" == "2" ]]; then
  record "todos: create two items" PASS "2 todos persisted"
else
  record "todos: create two items" FAIL "todo count=$TODO_COUNT"
fi

click_rel 57 315    # checkbox of first row (Write report; v3 todo row)
sleep 0.6
TODO_DONE="$(q "SELECT completed FROM todos WHERE id=2")"
if [[ "$TODO_DONE" == "1" ]]; then
  record "todos: check completed" PASS "todo id=2 completed=1"
else
  record "todos: check completed" FAIL "todo id=2 completed=$TODO_DONE"
fi
shot "05-todos"

click_rel 288 319   # delete first row (Buy milk; v3 todo action bar)
sleep 0.6
TODO_REMAIN="$(q "SELECT id || ':' || completed FROM todos")"
if [[ "$TODO_REMAIN" == "2:1" ]]; then
  record "todos: delete" PASS "todo id=1 removed; remaining $TODO_REMAIN"
else
  record "todos: delete" FAIL "remaining '$TODO_REMAIN'"
fi

# --- Settings: language, theme, hotkey ------------------------------------
click_rel 303 43    # Settings header button (v3: settings is a header action)
sleep 0.5
shot "06-settings"
click_rel 302 286   # English (v3 settings language segment)
sleep 0.6
LANG_SETTING="$(q "SELECT value FROM settings WHERE key='language'")"
REPORT_LOCALE="$(jget "$REPORT" i18n.locale 2>/dev/null || echo '?')"
if [[ "$LANG_SETTING" == "en" && "$REPORT_LOCALE" == "en" ]]; then
  record "i18n: switch to English" PASS "settings language=en, report i18n.locale=en"
else
  record "i18n: switch to English" FAIL "db=$LANG_SETTING report=$REPORT_LOCALE"
fi
shot "07-settings-en"

click_rel 190 177   # Dark theme (v3 theme tiles: Light / Dark / System)
sleep 0.7
THEME_SETTING="$(q "SELECT value FROM settings WHERE key='theme'")"
REPORT_THEME="$(jget "$REPORT" theme 2>/dev/null || echo '?')"
if [[ "$THEME_SETTING" == "dark" && "$REPORT_THEME" == "dark" ]]; then
  record "theme: switch to dark" PASS "settings theme=dark, report theme=dark"
else
  record "theme: switch to dark" FAIL "db=$THEME_SETTING report=$REPORT_THEME"
fi
shot "08-settings-dark"

# Scroll to the global shortcut card via the settings action menu.
click_rel 289 87    # settings action bar "..." (v3 settings subhead)
sleep 0.4
click_rel 170 260   # Shortcuts action (English menu row; v3)
sleep 0.7
click_rel 310 189   # v3 hotkey "Edit" toggle button
sleep 0.4
click_rel 150 260   # v3 hotkey input (revealed below the row)
sleep 0.2
xdotool key ctrl+a
xdotool type --delay 15 "Ctrl+Alt+K"
sleep 0.15
click_rel 75 300    # v3 "Apply" button
sleep 0.8
HK_SETTING="$(q "SELECT value FROM settings WHERE key='hotkey'")"
HK_REG="$(jget "$REPORT" hotkey.registered 2>/dev/null || echo '?')"
HK_BIND="$(jget "$REPORT" hotkey.binding 2>/dev/null || echo '?')"
if [[ "$HK_SETTING" == "Ctrl+Alt+K" && "$HK_REG" == "true" && "$HK_BIND" == "Ctrl+Alt+K" ]]; then
  record "hotkey: rebind via settings" PASS "binding Ctrl+Alt+K persisted and registered"
else
  record "hotkey: rebind via settings" FAIL "db=$HK_SETTING registered=$HK_REG binding=$HK_BIND"
fi
HK_BEFORE="$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["hotkey_events"]))' "$REPORT")"
xdotool key ctrl+alt+k
sleep 0.9
HK_AFTER="$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["hotkey_events"]))' "$REPORT")"
if [[ "$HK_AFTER" -gt "$HK_BEFORE" ]]; then
  record "hotkey: new binding triggers event" PASS "Ctrl+Alt+K event count $HK_BEFORE -> $HK_AFTER"
else
  record "hotkey: new binding triggers event" FAIL "no event for Ctrl+Alt+K"
fi
shot "09-settings-hotkey"
xdotool key Escape >/dev/null 2>&1 || true # close quick capture opened by the global hotkey
sleep 0.4

# --- Notes: delete selected note -------------------------------------------
click_rel 45 87     # Settings back button (returns to Todos; v3)
sleep 0.5
click_rel 113 82    # Notes tab (English labels)
sleep 0.5
click_rel 180 300   # re-open note id=3 (second card, v3)
sleep 0.5
click_rel 333 87    # editor action bar "..." (v3 editor subhead)
sleep 0.4
click_rel 170 378   # Delete note row (English, v3 action menu)
sleep 0.7
NOTE_REMAIN="$(q "SELECT count(*) FROM notes WHERE id=3")"
NOTES_TOTAL="$(q "SELECT count(*) FROM notes")"
if [[ "$NOTE_REMAIN" == "0" && "$NOTES_TOTAL" == "2" ]]; then
  record "notes: delete selected" PASS "note id=3 removed; 2 notes remain"
else
  record "notes: delete selected" FAIL "id3 rows=$NOTE_REMAIN total=$NOTES_TOTAL"
fi
ORPHAN_FILES="$(ls "$OUT/data/images" 2>/dev/null | wc -l | tr -d ' ')"
CLEANUP_OK="$(python3 - "$REPORT" "$INSERTED_IMAGE" <<'PY'
import json, sys
im = json.load(open(sys.argv[1]))["images"]
target = sys.argv[2].split("/")[-1] if sys.argv[2] else ""
ok = (
    im["cleanup_runs"] >= 1
    and len(im["removed_orphans"]) >= 1
    and (not target or target in im["removed_orphans"])
)
print("true" if ok else "false")
PY
)"
if [[ "$ORPHAN_FILES" == "0" && "$CLEANUP_OK" == "true" ]]; then
  record "image orphan cleanup on note delete" PASS "removed $INSERTED_IMAGE; images/ dir now empty"
else
  record "image orphan cleanup on note delete" FAIL "files=$ORPHAN_FILES cleanup_ok=$CLEANUP_OK inserted='$INSERTED_IMAGE'"
fi
shot "10-notes-after-delete"

# --- Restart: startup recovery --------------------------------------------
kill "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
APP_PID=""
sleep 0.6

REPORT2="$OUT/report-restart.json"
setsid "$BIN" \
  --data-dir "$OUT/data" \
  --report "$REPORT2" \
  --no-tray \
  > "$OUT/app-restart.log" 2>&1 < /dev/null &
APP_PID=$!
if ! wait_ready "$REPORT2"; then
  record "restart startup" FAIL "see $OUT/app-restart.log"
else
  sleep 1.5
  python3 - "$REPORT2" <<'PY' > "$OUT/restart-check.txt"
import json, sys
d = json.load(open(sys.argv[1]))
ok = (
    d["theme"] == "dark"
    and d["i18n"]["locale"] == "en"
    and d["hotkey"]["binding"] == "Ctrl+Alt+K"
    and d["hotkey"]["registered"] is True
    and d["db"]["schema_version"] == 4
    and d["db"]["newly_applied"] == []
    and d["db"]["note_count"] == 2
)
print("true" if ok else "false")
print(json.dumps({"theme": d["theme"], "locale": d["i18n"]["locale"], "hotkey": d["hotkey"], "db": {"schema_version": d["db"]["schema_version"], "newly_applied": d["db"]["newly_applied"], "note_count": d["db"]["note_count"]}}))
PY
  RESTART_OK="$(head -1 "$OUT/restart-check.txt")"
  TODOS_RESTORED="$(q "SELECT id || ':' || completed FROM todos")"
  WELCOME_RESTORED="$(q "SELECT count(*) FROM notes WHERE id=2 AND body LIKE '%edited%'")"
  if [[ "$RESTART_OK" == "true" && "$TODOS_RESTORED" == "2:1" && "$WELCOME_RESTORED" == "1" ]]; then
    record "startup recovery (notes/todos/settings/theme/hotkey)" PASS "theme=dark locale=en hotkey=Ctrl+Alt+K registered, schema v4 newly_applied=[], todo 2:1 restored"
  else
    record "startup recovery" FAIL "$(cat "$OUT/restart-check.txt"); todos='$TODOS_RESTORED' welcome_edited=$WELCOME_RESTORED"
  fi
  HK_BEFORE2="$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["hotkey_events"]))' "$REPORT2")"
  xdotool key ctrl+alt+k
  sleep 0.9
  HK_AFTER2="$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["hotkey_events"]))' "$REPORT2")"
  if [[ "$HK_AFTER2" -gt "$HK_BEFORE2" ]]; then
    record "hotkey restored after restart" PASS "persisted binding Ctrl+Alt+K triggered ($HK_BEFORE2 -> $HK_AFTER2)"
  else
    record "hotkey restored after restart" FAIL "no event after restart for Ctrl+Alt+K"
  fi
  shot "11-restart-restored"
fi
# --- Single-instance guard + IPC wake (second launch against same data dir) -
if kill -0 "$APP_PID" 2>/dev/null; then
  MAIN2="$(jget "$REPORT2" window.raw_handle | sed 's/^x11://')"
  IPC_READY="$(jget "$REPORT2" instance.ipc_ready 2>/dev/null || echo false)"
  WAKE_BEFORE="$(jget "$REPORT2" instance.wake_requests 2>/dev/null || echo 0)"
  xdotool windowminimize "$MAIN2" >/dev/null 2>&1 || true
  sleep 0.5
  DUP_OUT="$(timeout 10 "$BIN" --data-dir "$OUT/data" --no-tray --no-hotkey 2>&1)"
  DUP_CODE=$?
  WAKE_OK=0
  WAKE_AFTER="$WAKE_BEFORE"
  for _ in $(seq 1 30); do
    sleep 0.25
    WAKE_AFTER="$(jget "$REPORT2" instance.wake_requests 2>/dev/null || echo 0)"
    if [[ "${WAKE_AFTER:-0}" -gt "${WAKE_BEFORE:-0}" ]]; then
      WAKE_OK=1
      break
    fi
  done
  sleep 0.3
  ACTIVE="$(xdotool getactivewindow 2>/dev/null || true)"
  MAIN2_DEC="$(python3 -c 'import sys; print(int(sys.argv[1], 16))' "$MAIN2" 2>/dev/null || echo '')"
  if [[ "$DUP_CODE" == "3" && "$DUP_OUT" == *"already running"* && "$IPC_READY" == "true" && "$WAKE_OK" == "1" && "$ACTIVE" == "$MAIN2_DEC" ]]; then
    record "single-instance guard + IPC wake" PASS "second launch exited 3, show-window delivered (wake_requests $WAKE_BEFORE -> $WAKE_AFTER), main window active"
  else
    record "single-instance guard + IPC wake" FAIL "exit=$DUP_CODE ipc_ready=$IPC_READY wake=$WAKE_OK active='$ACTIVE' main='$MAIN2_DEC' out=$(printf '%s' "$DUP_OUT" | head -1)"
  fi
  WIN_STATE="$(xwininfo -id "$MAIN2" 2>/dev/null | awk '/Map State:/ {print $3}')"
  ABOVE_COUNT="$(xprop -id "$MAIN2" _NET_WM_STATE 2>/dev/null | grep -c '_NET_WM_STATE_ABOVE' || true)"
  if [[ "$WIN_STATE" == "IsViewable" && "$ABOVE_COUNT" -ge 1 ]]; then
    record "single-instance wake restores topmost window" PASS "window mapped ($WIN_STATE) with _NET_WM_STATE_ABOVE"
  else
    record "single-instance wake restores topmost window" FAIL "map_state='$WIN_STATE' above_count=$ABOVE_COUNT"
  fi
else
  record "single-instance guard + IPC wake" FAIL "first instance not running"
  record "single-instance wake restores topmost window" FAIL "first instance not running"
fi
kill "$APP_PID" 2>/dev/null || true
wait "$APP_PID" 2>/dev/null || true
APP_PID=""
sleep 0.4

# --- Gap milestone CLIs: backup / export / autostart -----------------------
BACKUP_DIR="$OUT/backup-test"
if "$BIN" --data-dir "$OUT/data" --backup "$BACKUP_DIR" > "$OUT/backup.log" 2>&1; then
  BACKUP_OK="$(python3 - "$BACKUP_DIR" <<'PY'
import json, os, sqlite3, sys
d = sys.argv[1]
ok = os.path.isfile(os.path.join(d, "tips.db")) and os.path.isfile(os.path.join(d, "backup.json"))
if ok:
    con = sqlite3.connect(os.path.join(d, "tips.db"))
    notes = con.execute("SELECT count(*) FROM notes").fetchone()[0]
    todos = con.execute("SELECT count(*) FROM todos").fetchone()[0]
    todos_done = con.execute("SELECT completed FROM todos").fetchone()[0]
    ok = notes == 2 and todos == 1 and todos_done == 1
print("true" if ok else "false")
PY
)"
  if [[ "$BACKUP_OK" == "true" ]]; then
    record "backup CLI (SQLite snapshot + manifest)" PASS "backup DB has 2 notes, 1 completed todo, backup.json present"
  else
    record "backup CLI (SQLite snapshot + manifest)" FAIL "backup contents unexpected; see $OUT/backup.log"
  fi
else
  record "backup CLI (SQLite snapshot + manifest)" FAIL "exit nonzero; see $OUT/backup.log"
fi

EXPORT_DIR="$OUT/export-test"
if "$BIN" --data-dir "$OUT/data" --export-notes "$EXPORT_DIR" > "$OUT/export.log" 2>&1; then
  EXPORT_COUNT="$(ls "$EXPORT_DIR/notes" 2>/dev/null | wc -l | tr -d ' ')"
  EXPORT_MD="$(grep -l '# Welcome to Tips' "$EXPORT_DIR"/notes/*.md 2>/dev/null | wc -l | tr -d ' ')"
  if [[ "$EXPORT_COUNT" == "2" && "$EXPORT_MD" -ge 1 && -f "$EXPORT_DIR/export.json" ]]; then
    record "export notes CLI (Markdown)" PASS "exported $EXPORT_COUNT notes with manifest"
  else
    record "export notes CLI (Markdown)" FAIL "count=$EXPORT_COUNT welcome_md=$EXPORT_MD"
  fi
else
  record "export notes CLI (Markdown)" FAIL "exit nonzero; see $OUT/export.log"
fi

XDG_TEST="$OUT/xdg-config"
AUTOSTART_FILE="$XDG_TEST/autostart/tips.desktop"
if XDG_CONFIG_HOME="$XDG_TEST" "$BIN" --install-autostart > "$OUT/autostart.log" 2>&1 && [[ -f "$AUTOSTART_FILE" ]] && grep -q '^Exec=' "$AUTOSTART_FILE" && grep -q '\[Desktop Entry\]' "$AUTOSTART_FILE"; then
  if XDG_CONFIG_HOME="$XDG_TEST" "$BIN" --remove-autostart >> "$OUT/autostart.log" 2>&1 && [[ ! -e "$AUTOSTART_FILE" ]]; then
    record "autostart CLI (XDG .desktop install/remove)" PASS "created and removed $AUTOSTART_FILE"
  else
    record "autostart CLI (XDG .desktop install/remove)" FAIL "remove failed; see $OUT/autostart.log"
  fi
else
  record "autostart CLI (XDG .desktop install/remove)" FAIL "install failed or desktop file missing; see $OUT/autostart.log"
fi

# --- Restore CLI: backup format (schema check + pre-restore backup + images) -
RESTORE_SRC="$OUT/restore-src"
cp -a "$OUT/data" "$RESTORE_SRC"
mkdir -p "$RESTORE_SRC/images"
cp "$TEST_IMG" "$RESTORE_SRC/images/restore-test.png"
python3 - "$RESTORE_SRC/tips.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
con.execute("UPDATE notes SET body = body || '\n\n![restore](images/restore-test.png)' WHERE id = 1")
con.commit()
PY
RESTORE_BACKUP="$OUT/restore-backup"
if "$BIN" --data-dir "$RESTORE_SRC" --backup "$RESTORE_BACKUP" > "$OUT/restore-backup.log" 2>&1; then
  python3 - "$RESTORE_SRC/tips.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
con.execute("UPDATE notes SET title = 'MUTATED LOCAL' WHERE id = 1")
con.execute("DELETE FROM todos")
con.commit()
PY
  rm -f "$RESTORE_SRC"/images/*
  if "$BIN" --data-dir "$RESTORE_SRC" --restore "$RESTORE_BACKUP" > "$OUT/restore.log" 2>&1; then
    RESTORE_OK="$(python3 - "$OUT/restore.log" "$RESTORE_SRC" <<'PY'
import json, os, sqlite3, sys
log, data = sys.argv[1], sys.argv[2]
try:
    summary = json.load(open(log))
except Exception as exc:
    print("bad-json:%s" % exc)
    raise SystemExit(0)
con = sqlite3.connect(os.path.join(data, "tips.db"))
notes = con.execute("SELECT count(*) FROM notes").fetchone()[0]
todo = con.execute("SELECT completed FROM todos").fetchone()
title1 = con.execute("SELECT title FROM notes WHERE id=1").fetchone()
pre = summary.get("pre_restore_backup") or ""
pre_ok = False
if pre and os.path.isfile(os.path.join(pre, "tips.db")):
    pcon = sqlite3.connect(os.path.join(pre, "tips.db"))
    pre_title = pcon.execute("SELECT title FROM notes WHERE id=1").fetchone()
    pre_ok = bool(pre_title and pre_title[0] == "MUTATED LOCAL")
img_ok = os.path.isfile(os.path.join(data, "images", "restore-test.png"))
ok = (
    summary.get("format") == "backup"
    and summary.get("schema_version") == 4
    and summary.get("notes") == 2
    and summary.get("todos") == 1
    and "restore-test.png" in (summary.get("images_restored") or [])
    and notes == 2
    and todo == (1,)
    and title1 == ("Welcome to Tips",)
    and pre_ok
    and img_ok
)
print("true" if ok else "summary=%s notes=%s todo=%s title1=%s pre_ok=%s img_ok=%s" % (summary, notes, todo, title1, pre_ok, img_ok))
PY
)"
    if [[ "$RESTORE_OK" == "true" ]]; then
      record "restore CLI (backup, schema validated, auto pre-backup, images)" PASS "restored 2 notes + todo + image; pre-restore copy contains mutated local data"
    else
      record "restore CLI (backup, schema validated, auto pre-backup, images)" FAIL "$RESTORE_OK"
    fi
  else
    record "restore CLI (backup, schema validated, auto pre-backup, images)" FAIL "exit nonzero; see $OUT/restore.log"
  fi
else
  record "restore CLI (backup, schema validated, auto pre-backup, images)" FAIL "fixture backup failed; see $OUT/restore-backup.log"
fi

# --- Restore CLI: reject a backup with a newer schema version --------------
BAD_RESTORE="$OUT/bad-restore"
cp -a "$RESTORE_BACKUP" "$BAD_RESTORE"
python3 - "$BAD_RESTORE/tips.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
con.execute("INSERT INTO schema_migrations(version, name) VALUES (99, 'future')")
con.commit()
PY
PRE_DIRS_BEFORE="$(ls -d "$RESTORE_SRC"/backups/pre-restore-* 2>/dev/null | wc -l | tr -d ' ')"
if "$BIN" --data-dir "$RESTORE_SRC" --restore "$BAD_RESTORE" > "$OUT/restore-bad.log" 2>&1; then
  record "restore rejects newer schema" FAIL "restore unexpectedly succeeded"
else
  PRE_DIRS_AFTER="$(ls -d "$RESTORE_SRC"/backups/pre-restore-* 2>/dev/null | wc -l | tr -d ' ')"
  TITLE_AFTER="$(python3 - "$RESTORE_SRC/tips.db" <<'PY'
import sqlite3, sys
con = sqlite3.connect(sys.argv[1])
print(con.execute("SELECT title FROM notes WHERE id=1").fetchone()[0])
PY
)"
  if grep -qi "schema v99 is newer than supported" "$OUT/restore-bad.log" && [[ "$TITLE_AFTER" == "Welcome to Tips" && "$PRE_DIRS_BEFORE" == "$PRE_DIRS_AFTER" ]]; then
    record "restore rejects newer schema" PASS "schema v99 rejected before backup/mutation: $(head -1 "$OUT/restore-bad.log")"
  else
    record "restore rejects newer schema" FAIL "title='$TITLE_AFTER' pre_dirs=$PRE_DIRS_BEFORE->$PRE_DIRS_AFTER log=$(head -1 "$OUT/restore-bad.log")"
  fi
fi

# --- Restore CLI: export Markdown directory ---------------------------------
RESTORE_EXPORT="$OUT/restore-export"
EXPORT_TARGET="$OUT/restore-export-target"
cp -a "$OUT/data" "$EXPORT_TARGET"
if "$BIN" --data-dir "$RESTORE_SRC" --export-notes "$RESTORE_EXPORT" > "$OUT/restore-export.log" 2>&1 \
  && "$BIN" --data-dir "$EXPORT_TARGET" --restore "$RESTORE_EXPORT" > "$OUT/restore-from-export.log" 2>&1; then
  EXPORT_RESTORE_OK="$(python3 - "$OUT/restore-from-export.log" "$EXPORT_TARGET" <<'PY'
import json, os, sqlite3, sys
summary = json.load(open(sys.argv[1]))
data = sys.argv[2]
con = sqlite3.connect(os.path.join(data, "tips.db"))
notes = con.execute("SELECT count(*) FROM notes").fetchone()[0]
img_ok = os.path.isfile(os.path.join(data, "images", "restore-test.png"))
pre = summary.get("pre_restore_backup") or ""
ok = (
    summary.get("format") == "export"
    and summary.get("notes") == 2
    and summary.get("schema_version") == 4
    and summary.get("pre_restore_backup") is not None
    and os.path.isfile(os.path.join(pre, "tips.db"))
    and notes == 2
    and img_ok
)
print("true" if ok else "summary=%s notes=%s img_ok=%s" % (summary, notes, img_ok))
PY
)"
  if [[ "$EXPORT_RESTORE_OK" == "true" ]]; then
    record "restore CLI (export Markdown + referenced images)" PASS "restored 2 notes and referenced image from export dir; pre-restore backup kept"
  else
    record "restore CLI (export Markdown + referenced images)" FAIL "$EXPORT_RESTORE_OK"
  fi
else
  record "restore CLI (export Markdown + referenced images)" FAIL "export/restore failed; see $OUT/restore-export.log / restore-from-export.log"
fi

# --- Scheduled backups: startup + daily (once per day) ---------------------
SCHED_CFG="$( "$BIN" --data-dir "$OUT/data" --backup-schedule both 2>&1 )"
SCHED_DIR_BEFORE="$(ls -d "$OUT/data"/backups/*/ 2>/dev/null | wc -l | tr -d ' ')"
REPORT_SCHED="$OUT/report-sched.json"
setsid "$BIN" \
  --data-dir "$OUT/data" \
  --report "$REPORT_SCHED" \
  --no-tray --no-hotkey \
  > "$OUT/app-sched.log" 2>&1 < /dev/null &
APP_PID=$!
if wait_ready "$REPORT_SCHED"; then
  sleep 0.8
  SCHED1_OK="$(python3 - "$REPORT_SCHED" "$OUT/data/tips.db" <<'PY'
import datetime, json, os, sqlite3, sys
report = json.load(open(sys.argv[1]))
b = report["backup"]
today = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
con = sqlite3.connect(sys.argv[2])
stored = con.execute("SELECT value FROM settings WHERE key='backup_last_daily'").fetchone()
startup = b.get("startup_backup") or ""
daily = b.get("daily_backup") or ""
ok = (
    b.get("on_startup") is True
    and b.get("daily") is True
    and bool(startup) and os.path.isfile(os.path.join(startup, "tips.db"))
    and bool(daily) and os.path.isfile(os.path.join(daily, "tips.db"))
    and b.get("last_daily") == today
    and b.get("daily_skipped") is False
    and stored == (today,)
    and not b.get("error")
)
print("true" if ok else "backup=%s stored=%s today=%s" % (b, stored, today))
PY
)"
  if [[ "$SCHED1_OK" == "true" ]]; then
    record "scheduled backups (startup + daily on first run)" PASS "config=$SCHED_CFG; startup and daily backup dirs created, last_daily recorded"
  else
    record "scheduled backups (startup + daily on first run)" FAIL "$SCHED1_OK"
  fi
  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
  sleep 0.5
  SCHED_DIR_MID="$(ls -d "$OUT/data"/backups/*/ 2>/dev/null | wc -l | tr -d ' ')"
  REPORT_SCHED2="$OUT/report-sched2.json"
  setsid "$BIN" \
    --data-dir "$OUT/data" \
    --report "$REPORT_SCHED2" \
    --no-tray --no-hotkey \
    > "$OUT/app-sched2.log" 2>&1 < /dev/null &
  APP_PID=$!
  if wait_ready "$REPORT_SCHED2"; then
    sleep 0.8
    kill "$APP_PID" 2>/dev/null || true
    wait "$APP_PID" 2>/dev/null || true
    APP_PID=""
    sleep 0.4
    SCHED_DIR_AFTER="$(ls -d "$OUT/data"/backups/*/ 2>/dev/null | wc -l | tr -d ' ')"
    SCHED2_OK="$(python3 - "$REPORT_SCHED2" "$SCHED_DIR_BEFORE" "$SCHED_DIR_MID" "$SCHED_DIR_AFTER" <<'PY'
import json, os, sys
report = json.load(open(sys.argv[1]))
b = report["backup"]
before, mid, after = (int(x) for x in sys.argv[2:5])
startup = b.get("startup_backup") or ""
daily = b.get("daily_backup")
ok = (
    b.get("on_startup") is True
    and b.get("daily") is True
    and bool(startup) and os.path.isfile(os.path.join(startup, "tips.db"))
    and daily is None
    and b.get("daily_skipped") is True
    and not b.get("error")
    and mid == before + 2
    and after == mid + 1
)
print("true" if ok else "backup=%s counts=%s->%s->%s" % (b, before, mid, after))
PY
)"
    if [[ "$SCHED2_OK" == "true" ]]; then
      record "scheduled backups (daily skipped on same-day restart)" PASS "restart only added startup backup; counts $SCHED_DIR_BEFORE -> $SCHED_DIR_MID -> $SCHED_DIR_AFTER"
    else
      record "scheduled backups (daily skipped on same-day restart)" FAIL "$SCHED2_OK"
    fi
  else
    record "scheduled backups (daily skipped on same-day restart)" FAIL "second run did not start; see $OUT/app-sched2.log"
  fi
else
  record "scheduled backups (startup + daily on first run)" FAIL "app did not start; see $OUT/app-sched.log"
  record "scheduled backups (daily skipped on same-day restart)" FAIL "first run failed"
  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
fi

# --- Settings restore entry (real UI button) -------------------------------
REPORT_UI_RESTORE="$OUT/report-ui-restore.json"
setsid "$BIN" \
  --data-dir "$OUT/data" \
  --report "$REPORT_UI_RESTORE" \
  --no-tray --no-hotkey \
  > "$OUT/app-ui-restore.log" 2>&1 < /dev/null &
APP_PID=$!
if wait_ready "$REPORT_UI_RESTORE"; then
  sleep 1.2
  click_rel 303 43   # Settings header button (v3: settings is a header action)
  sleep 0.5
  click_rel 289 87   # settings action bar "..." (v3 settings subhead)
  sleep 0.4
  click_rel 170 402  # Data & backup action (English menu row; v3)
  sleep 0.7
  shot "13-settings-data"
  click_rel 120 392  # Restore latest backup -> confirmation dialog (v3)
  sleep 0.5
  shot "13b-restore-confirm"
  click_rel 305 387  # Confirm Restore in dialog (v3)
  sleep 1.2
  UI_RESTORE_OK="$(python3 - "$REPORT_UI_RESTORE" "$OUT/data/tips.db" <<'PY'
import json, os, sqlite3, sys
report = json.load(open(sys.argv[1]))
b = report["backup"]
pre = b.get("last_restore_pre_backup") or ""
con = sqlite3.connect(sys.argv[2])
notes = con.execute("SELECT count(*) FROM notes").fetchone()[0]
ok = (
    b.get("restore_runs", 0) >= 1
    and b.get("last_restore_format") == "backup"
    and bool(b.get("last_restore_source"))
    and bool(pre) and os.path.isfile(os.path.join(pre, "tips.db"))
    and b.get("last_restore_error") is None
    and notes == 2
)
print("true" if ok else "backup=%s notes=%s" % (b, notes))
PY
)"
  if [[ "$UI_RESTORE_OK" == "true" ]]; then
    record "settings restore entry (UI button)" PASS "clicked Restore latest backup; report restore_runs>=1, pre-restore backup created, notes=2 (screenshot 13-settings-data.png)"
  else
    record "settings restore entry (UI button)" FAIL "$UI_RESTORE_OK"
  fi
  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
  sleep 0.4
else
  record "settings restore entry (UI button)" FAIL "app did not start; see $OUT/app-ui-restore.log"
  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
fi

# --- UI polish: default no terminal, debug toggle, font, opacity, drag/resize
UI_DIR="$OUT/ui-polish"
mkdir -p "$UI_DIR"
UI_REPORT="$UI_DIR/report.json"
setsid "$BIN" \
  --data-dir "$UI_DIR/data" \
  --report "$UI_REPORT" \
  --main-bounds 100,100,380,680 \
  --no-tray --no-hotkey --no-single-instance \
  > "$UI_DIR/app.log" 2>&1 < /dev/null &
APP_PID=$!
if wait_ready "$UI_REPORT"; then
  sleep 2.0
  shot "14-default-no-terminal"
  UI_DEFAULT_OK="$(python3 - "$UI_REPORT" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
ui = d["ui"]
ok = (
    ui["opacity_percent"] == 100
    and ui["font_size"] == 14
    and ui["font_rem_size"] == 16
    and ui["debug_terminal_enabled"] is False
    and ui["debug_terminal_visible"] is False
    and ui["debug_terminal_forced"] is False
    and ui["layout_mode"] == "stacked"
    and ui["window_resizable"] is True
    and abs(ui["min_window_width"] - 360.0) < 0.1
    and abs(ui["min_window_height"] - 480.0) < 0.1
    and not d["errors"]
)
print("true" if ok else json.dumps(ui))
PY
)"
  if [[ "$UI_DEFAULT_OK" == "true" ]]; then
    record "default startup: no debug terminal (screenshot 14)" PASS "debug_terminal off/hidden by default; opacity=100 font=14 stacked layout, resizable min 360x480"
  else
    record "default startup: no debug terminal" FAIL "$UI_DEFAULT_OK"
  fi

  click_rel 303 43    # Settings header button (v3: settings is a header action) (zh labels)
  sleep 0.5
  click_rel 289 87    # settings action bar "..." (v3 settings subhead)
  sleep 0.4
  click_rel 170 290   # Window & terminal action (zh menu row; scrolls to window/dev cards)
  sleep 0.8
  click_rel 316 377   # "switch-debug" toggle (v3 developer row)
  sleep 0.7
  UI_TERM_ON="$(python3 - "$UI_REPORT" "$UI_DIR/data/tips.db" <<'PY'
import json, sqlite3, sys
d = json.load(open(sys.argv[1])); ui = d["ui"]
con = sqlite3.connect(sys.argv[2])
row = con.execute("SELECT value FROM settings WHERE key='debug_terminal'").fetchone()
print("true" if ui["debug_terminal_enabled"] is True and ui["debug_terminal_visible"] is True and row and row[0] == "1" else "ui=%s db=%s" % (ui, row))
PY
)"
  if [[ "$UI_TERM_ON" == "true" ]]; then
    record "settings debug terminal toggle on" PASS "switch-debug enabled debug terminal panel; setting persisted"
  else
    record "settings debug terminal toggle on" FAIL "$UI_TERM_ON"
  fi
  click_rel 316 377   # Toggle debug terminal off again via switch-debug
  sleep 0.6
  UI_TERM_OFF="$(python3 - "$UI_REPORT" "$UI_DIR/data/tips.db" <<'PY'
import json, sqlite3, sys
d = json.load(open(sys.argv[1])); ui = d["ui"]
con = sqlite3.connect(sys.argv[2])
row = con.execute("SELECT value FROM settings WHERE key='debug_terminal'").fetchone()
print("true" if ui["debug_terminal_enabled"] is False and ui["debug_terminal_visible"] is False and row and row[0] == "0" else "ui=%s db=%s" % (ui, row))
PY
)"
  if [[ "$UI_TERM_OFF" == "true" ]]; then
    record "settings debug terminal toggle off" PASS "toggle hidden again; setting persisted off"
  else
    record "settings debug terminal toggle off" FAIL "$UI_TERM_OFF"
  fi

  click_rel 289 87    # settings action bar "..." (v3 settings subhead)
  sleep 0.4
  click_rel 170 190   # Appearance & theme action (zh menu row; scrolls back to the top card)
  sleep 0.8
  click_rel 250 462   # Font size slider (v3): 14 px -> 16 px
  sleep 0.8
  UI_FONT_OK="$(python3 - "$UI_REPORT" "$UI_DIR/data/tips.db" <<'PY'
import json, sqlite3, sys
d = json.load(open(sys.argv[1])); ui = d["ui"]
con = sqlite3.connect(sys.argv[2])
row = con.execute("SELECT value FROM settings WHERE key='font_size'").fetchone()
ok = ui["font_size"] == 16 and ui["font_rem_size"] == 18 and row and row[0] == "16" and not d["errors"]
print("true" if ok else "ui=%s db=%s" % (ui, row))
PY
)"
  shot "15-font-large"
  if [[ "$UI_FONT_OK" == "true" ]]; then
    record "font size setting (16px large) persisted" PASS "report ui.font_size=16 rem=18, db setting=16 (screenshot 15)"
  else
    record "font size setting" FAIL "$UI_FONT_OK"
  fi

  # Drag opacity slider thumb from 100% to 70% (v3 reading card, px layout).
  xdotool mousemove "$((WX + 284))" "$((WY + 533))" >/dev/null 2>&1 || true
  sleep 0.2
  xdotool mousedown 1 >/dev/null 2>&1 || true
  sleep 0.2
  for step in 280 275 270 265 261; do
    xdotool mousemove "$((WX + step))" "$((WY + 533))" >/dev/null 2>&1 || true
    sleep 0.06
  done
  xdotool mouseup 1 >/dev/null 2>&1 || true
  sleep 0.7
  UI_OPACITY_OK="$(python3 - "$UI_REPORT" "$UI_DIR/data/tips.db" <<'PY'
import json, sqlite3, sys
d = json.load(open(sys.argv[1])); ui = d["ui"]
con = sqlite3.connect(sys.argv[2])
row = con.execute("SELECT value FROM settings WHERE key='opacity'").fetchone()
ok = ui["opacity_percent"] == 70 and row and row[0] == "70" and not d["errors"]
print("true" if ok else "ui=%s db=%s" % (ui, row))
PY
)"
  shot "16-opacity-70"
  if [[ "$UI_OPACITY_OK" == "true" ]]; then
    record "opacity setting (70% slider) persisted" PASS "report ui.opacity_percent=70, db setting=70 (screenshot 16)"
  else
    record "opacity setting" FAIL "$UI_OPACITY_OK"
  fi

  click_rel 45 87     # Settings back button -> Notes (v3 subpage has no tabs)
  sleep 0.5
  MAIN_UI="$(jget "$UI_REPORT" window.raw_handle | sed 's/^x11://')"
  read -r BX BY <<< "$(xwin_xy "$MAIN_UI")"
  xdotool mousemove "$((BX + 120))" "$((BY + 44))" >/dev/null 2>&1 || true
  sleep 0.2
  xdotool mousedown 1 >/dev/null 2>&1 || true
  sleep 0.25
  for off in 10 20 30 40 50 60 70; do
    xdotool mousemove "$((BX + 120 + off))" "$((BY + 44 + off * 45 / 70))" >/dev/null 2>&1 || true
    sleep 0.05
  done
  xdotool mouseup 1 >/dev/null 2>&1 || true
  sleep 0.8
  read -r NX NY <<< "$(xwin_xy "$MAIN_UI")"
  UI_DRAG_OK="$(python3 - "$UI_REPORT" "$BX" "$BY" "$NX" "$NY" <<'PY'
import json, sys
r = json.load(open(sys.argv[1])); ui = r["ui"]
bx, by, nx, ny = map(float, sys.argv[2:6])
ok = ui["drag_events"] >= 1 and abs((nx - bx) - 70) <= 6 and abs((ny - by) - 45) <= 6 and not r["errors"]
print("true" if ok else "events=%s delta=%.1f,%.1f" % (ui["drag_events"], nx - bx, ny - by))
PY
)"
  scrot -o -a "${NX},${NY},380,680" "$OUT/17-drag-moved.png" >/dev/null 2>&1 || true
  if [[ "$UI_DRAG_OK" == "true" ]]; then
    record "titlebar drag moves window" PASS "bounds ${BX},${BY} -> ${NX},${NY}; drag_events>=1; click not misfired (screenshot 17)"
  else
    record "titlebar drag" FAIL "$UI_DRAG_OK (${BX},${BY} -> ${NX},${NY})"
  fi

  # Resize from bottom-right corner to ~680x720 (wide responsive layout).
  xdotool mousemove "$((NX + 380 - 26))" "$((NY + 680 - 26))" >/dev/null 2>&1 || true
  sleep 0.2
  xdotool mousedown 1 >/dev/null 2>&1 || true
  sleep 0.25
  for off in 40 80 120 160 200 240 280 300; do
    xdotool mousemove "$((NX + 380 - 26 + off))" "$((NY + 680 - 26 + off * 40 / 300))" >/dev/null 2>&1 || true
    sleep 0.05
  done
  xdotool mouseup 1 >/dev/null 2>&1 || true
  sleep 0.9
  read -r RW RH <<< "$(xwin_wh "$MAIN_UI")"
  UI_RESIZE_OK="$(python3 - "$UI_REPORT" "$RW" "$RH" <<'PY'
import json, sys
r = json.load(open(sys.argv[1])); ui = r["ui"]
w, h = int(sys.argv[2]), int(sys.argv[3])
ok = (
    ui["resize_events"] >= 1
    and ui["last_resize_edge"] == "bottom-right"
    and ui["layout_mode"] == "wide"
    and 640 <= w <= 760
    and 690 <= h <= 800
    and not r["errors"]
)
print("true" if ok else "ui=%s size=%sx%s" % (ui, w, h))
PY
)"
  scrot -o -a "${NX},${NY},${RW},${RH}" "$OUT/18-resize-wide.png" >/dev/null 2>&1 || true
  if [[ "$UI_RESIZE_OK" == "true" ]]; then
    record "corner resize + responsive wide layout" PASS "bottom-right resize -> ${RW}x${RH}, layout_mode=wide (screenshot 18)"
  else
    record "corner resize" FAIL "$UI_RESIZE_OK"
  fi

  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
  sleep 0.5

  UI_REPORT2="$UI_DIR/report-cli.json"
  setsid "$BIN" \
    --data-dir "$UI_DIR/data" \
    --report "$UI_REPORT2" \
    --main-bounds 100,100,380,680 \
    --no-tray --no-hotkey --no-single-instance \
    --debug-terminal \
    > "$UI_DIR/app-cli.log" 2>&1 < /dev/null &
  APP_PID=$!
  if wait_ready "$UI_REPORT2"; then
    sleep 1.6
    shot "19-debug-terminal-flag"
    UI_CLI_OK="$(python3 - "$UI_REPORT2" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); ui = d["ui"]
ok = (
    ui["opacity_percent"] == 70
    and ui["font_size"] == 16
    and ui["debug_terminal_enabled"] is False
    and ui["debug_terminal_forced"] is True
    and ui["debug_terminal_visible"] is True
    and not d["errors"]
)
print("true" if ok else json.dumps(ui))
PY
)"
    if [[ "$UI_CLI_OK" == "true" ]]; then
      record "settings persistence after restart + --debug-terminal flag" PASS "opacity=70, font=16 restored; debug terminal forced visible by CLI (screenshot 19)"
    else
      record "settings persistence + --debug-terminal" FAIL "$UI_CLI_OK"
    fi
  else
    record "settings persistence + --debug-terminal" FAIL "app did not start; see $UI_DIR/app-cli.log"
  fi
  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
  sleep 0.4
else
  record "default startup: no debug terminal" FAIL "app did not start; see $UI_DIR/app.log"
  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
  APP_PID=""
fi

# --- HiDPI smoke test (GPUI_X11_SCALE_FACTOR=2) ----------------------------
HIDPI_DIR="$OUT/hidpi"
mkdir -p "$HIDPI_DIR"
HIDPI_REPORT="$HIDPI_DIR/report.json"
GPUI_X11_SCALE_FACTOR=2 setsid "$BIN" \
  --data-dir "$HIDPI_DIR/data" \
  --report "$HIDPI_REPORT" \
  --main-bounds 60,40,380,480 \
  --no-tray --no-hotkey --no-single-instance \
  > "$HIDPI_DIR/app.log" 2>&1 < /dev/null &
APP_PID=$!
HIDPI_READY=0
for _ in $(seq 1 60); do
  sleep 0.5
  if ! kill -0 "$APP_PID" 2>/dev/null; then break; fi
  if [[ -f "$HIDPI_REPORT" ]] && [[ "$(jget "$HIDPI_REPORT" window.raw_handle 2>/dev/null || true)" == x11:0x* ]]; then
    HIDPI_READY=1
    break
  fi
done
if [[ "$HIDPI_READY" == "1" ]]; then
  sleep 3.5
  HMAIN="$(jget "$HIDPI_REPORT" window.raw_handle | sed 's/^x11://')"
  read -r HW HH <<< "$(xwin_wh "$HMAIN")"
  BOUNDS_OK="$(python3 - "$HIDPI_REPORT" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
b = d["window"]["initial_bounds"]
ok = (
    b is not None
    and abs(b[2] - 380.0) < 0.6
    and abs(b[3] - 480.0) < 0.6
    and not d["errors"]
)
print("true" if ok else "false")
PY
)"
  if [[ "$HW" == "760" && "$HH" == "960" && "$BOUNDS_OK" == "true" ]]; then
    record "HiDPI 2x (physical 760x960 for logical 380x480)" PASS "GPUI_X11_SCALE_FACTOR=2; logical bounds preserved, no errors"
  else
    record "HiDPI 2x (physical 760x960 for logical 380x480)" FAIL "physical=${HW}x${HH} logical_ok=$BOUNDS_OK"
  fi
  xdotool windowmove "$HMAIN" 5 5 >/dev/null 2>&1 || true
  sleep 0.8
  read -r SX SY <<< "$(xwin_xy "$HMAIN")"
  if [[ "$SX" == "0" && "$SY" == "0" ]]; then
    record "HiDPI 2x snap to screen origin" PASS "windowmove(5,5) -> physical 0,0"
  else
    record "HiDPI 2x snap to screen origin" FAIL "actual physical ${SX},${SY}"
  fi
  scrot -o -a "0,0,760,960" "$OUT/12-hidpi-2x.png" >/dev/null 2>&1 || true
else
  record "HiDPI 2x" FAIL "app did not start; see $HIDPI_DIR/app.log"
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

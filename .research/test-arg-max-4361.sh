#!/usr/bin/env bash
# Regression test for GitHub issue #4361 — deterministic, offline.
#
# Four dispatcher helper scripts used to crash with
#   jq: Argument list too long
# once the assignment-id set exceeded Linux's per-single-argument limit
# MAX_ARG_STRLEN (131072 bytes = 128 KiB), because they passed the whole id set
# to jq as ONE `--argjson` command-line value. ARG_MAX (the 2 MiB total) is NOT
# the wall — the per-argument cap is. The fix routes the big value through a
# tempfile + `--slurpfile` (the existing retry-remint.sh idiom).
#
# This test builds an archive whose UNIQUE task_id array is engineered to exceed
# 128 KiB, then runs each of the four scripts against it and asserts NONE emit
# "Argument list too long" and each exits cleanly. It FAILS against the pre-fix
# scripts (they crash) and PASSES against the fixed ones — this is the IG3
# fails-before / passes-after evidence.
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
FAIL=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; FAIL=1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

AL="$TMP/action-list.json"
ASG="$TMP/assignments.json"
ASGA="$TMP/assignments-archive.json"
BL="$TMP/backlog.json"
OBJ="$TMP/objective.json"
ISSUES="$TMP/issues.json"
SIG="$TMP/2026-12-31-seg-tier1d.json"
NOW="2026-12-31T12:00:00Z"

echo "== arg-max (#4361) regression test =="

# --- fixtures ---------------------------------------------------------------
# Action-list: a few real open rows (so honest-claimable computations run).
cat > "$AL" <<'JSON'
{"generated":"2026-12-31T00:00:00Z","items":[
  {"id":"gap-1-real-open","action":"real","owner_role":"pm-backend","priority":"medium","status":"open","source":"seed","deadline":null,"dependency":null,"depends_on":[]},
  {"id":"gap-1-real-open-two","action":"real2","owner_role":"pm-backend","priority":"high","status":"open","source":"seed","deadline":null,"dependency":null,"depends_on":[]}
]}
JSON

# Primary assignments: one small row.
cat > "$ASG" <<'JSON'
{"generated":"2026-12-31T00:00:00Z","assignments":[
  {"task_id":"gap-1-real-open","branch":"auto-impl/x","status":"review","claimed_at":"2026-12-01T00:00:00Z","last_updated":"2026-12-02T00:00:00Z"}
]}
JSON

# Archive: ENGINEERED to push the unique task_id array past 128 KiB. Each id is
# ~49 chars; 3200 rows => ~166 KB array, comfortably over MAX_ARG_STRLEN. All
# "merged" so pick-target-epic's not-claimable set is equally oversized.
jq -n --argjson n 3200 '
  { generated: "2026-12-31T00:00:00Z",
    assignments: [ range(0;$n)
      | { task_id: ("ghost-archive-code-review-finding-row-" + ((. + 1000000) | tostring) + "-xyz"),
          branch: "auto-impl/ghost",
          status: "merged",
          claimed_at: "2026-01-01T00:00:00Z",
          last_updated: "2026-01-02T00:00:00Z" } ] }' > "$ASGA"

cat > "$BL"     <<'JSON'
{"version":1,"items":[]}
JSON
printf '[]\n'  > "$ISSUES"
cat > "$SIG"    <<'JSON'
{"segment":"seg","generated":"2026-12-31","signals":[]}
JSON

# --- fixture sanity: the id array MUST exceed 128 KiB, else the test is a no-op -
ARR_BYTES=$(jq -s '[ .[].assignments[]?.task_id ] | unique' "$ASG" "$ASGA" | wc -c)
MAX_ARG_STRLEN=131072
if [ "$ARR_BYTES" -gt "$MAX_ARG_STRLEN" ]; then
  ok "fixture id-array is $ARR_BYTES bytes (> MAX_ARG_STRLEN $MAX_ARG_STRLEN) — exercises the bug"
else
  bad "fixture id-array only $ARR_BYTES bytes (<= $MAX_ARG_STRLEN) — would NOT trigger E2BIG; test is meaningless"
fi

# --- helper: run a script, assert no E2BIG and clean exit ---------------------
assert_no_e2big() {
  local label="$1"; shift
  local out rc
  out=$("$@" 2>&1); rc=$?
  if printf '%s' "$out" | grep -qi "Argument list too long"; then
    bad "$label crashed with E2BIG (jq: Argument list too long)"
  elif [ "$rc" -ne 0 ]; then
    bad "$label exited non-zero ($rc) without E2BIG: $(printf '%s' "$out" | tail -1)"
  else
    ok "$label ran clean over a >128 KiB id set (exit 0, no E2BIG)"
  fi
}

# --- 1. backlog-refill.sh (dry-run; HONEST + CANDIDATES both read the id set) -
assert_no_e2big "backlog-refill.sh" env \
  BACKLOG_REFILL_NOW="$NOW" ACTION_LIST="$AL" ASSIGN="$ASG" ASSIGN_ARCHIVE="$ASGA" \
  BACKLOG_FILE="$BL" BUFFER_FLOOR=9999 BUFFER_TARGET=72 BUFFER_CEIL=120 \
  bash "$HERE/backlog-refill.sh"

# --- 2. issue-ingest.sh (dry-run; CANDIDATES reads the id set) ----------------
assert_no_e2big "issue-ingest.sh" env \
  ISSUE_INGEST_NOW="$NOW" GH_ISSUES_FILE="$ISSUES" ACTION_LIST="$AL" \
  ASSIGN="$ASG" ASSIGN_ARCHIVE="$ASGA" \
  bash "$HERE/issue-ingest.sh"

# --- 3. pick-target-epic.sh (read-only; STATS reads the not-claimable set) ----
assert_no_e2big "pick-target-epic.sh" \
  bash "$HERE/pick-target-epic.sh" \
    --action-list "$AL" --assignments "$ASG" --archive "$ASGA" --objective "$OBJ"

# --- 4. signals-promote.sh (dry-run; HONEST reads the id set) -----------------
assert_no_e2big "signals-promote.sh" env \
  SIGNALS_PROMOTE_NOW="$NOW" ACTION_LIST="$AL" ASSIGN="$ASG" ASSIGN_ARCHIVE="$ASGA" \
  BACKLOG_FILE="$BL" SIGNALS_GLOB="$TMP/*tier1d*.json" DEV_LOG_FILE=/dev/null \
  BUFFER_FLOOR=9999 BUFFER_TARGET=72 BUFFER_CEIL=120 \
  bash "$HERE/signals-promote.sh"

echo
if [ "$FAIL" = "0" ]; then echo "==> arg-max (#4361) regression test PASSED"; exit 0
else echo "==> arg-max (#4361) regression test FAILED"; exit 1; fi

#!/usr/bin/env bash
# research-land-monitor.test.sh — offline unit test for research-land-monitor.sh.
# No gh / network / real git history needed: drives the monitor with a
# COMMITS_FILE fixture (tab-separated DAY<TAB>SHA<TAB>SUBJECT, newest-first)
# and a frozen NOW_EPOCH. Sibling of lag-floor-guard.test.sh.
# Run locally: `bash scripts/research-land-monitor.test.sh`.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MON="$HERE/research-land-monitor.sh"
# Frozen "today" matches the task that motivated the monitor (2026-12-05).
NOW=$(date -u -d '2026-12-05T12:00:00Z' +%s)

FIX="$(mktemp)"; ERR="$(mktemp)"
trap 'rm -f "$FIX" "$ERR"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

# Write a newest-first commit log. Args: list of "DAY SHA SUBJECT" lines given
# oldest-first for readability; we reverse to newest-first for the fixture.
fixture() {
  : > "$FIX"
  local lines=("$@")
  local i
  for (( i=${#lines[@]}-1; i>=0; i-- )); do
    # split "DAY SHA SUBJECT..." into tab-separated day/sha/subject
    local rest="${lines[$i]}"
    local day="${rest%% *}"; rest="${rest#* }"
    local sha="${rest%% *}"; rest="${rest#* }"
    printf '%s\t%s\t%s\n' "$day" "$sha" "$rest" >> "$FIX"
  done
}

run() { COMMITS_FILE="$FIX" NOW_EPOCH="$NOW" "$MON" "$@"; }

# Window with grace-today and --days 7, NOW=2026-12-05 => 11-28 .. 12-04.

# 1. DoD state: a routine brief every day 11-28..12-04 -> exit 0, no gap.
fixture \
  "2026-11-28 aaa1111aa research: 2026-11-28 brief" \
  "2026-11-29 bbb2222bb research: 2026-11-29 brief" \
  "2026-11-30 ccc3333cc research: 2026-11-30 brief" \
  "2026-12-01 ddd4444dd research: 2026-12-01 brief" \
  "2026-12-02 eee5555ee research: 2026-12-02 brief" \
  "2026-12-03 fff6666ff research: 2026-12-03 brief" \
  "2026-12-04 ggg7777gg research: 2026-12-04 brief"
run >/dev/null 2>"$ERR" || fail "7 consecutive days must exit 0 (no gap)"
grep -q "no silent drop" "$ERR" || fail "clean-run ok line missing"

# 2. Regression scenario: 2026-12-03 brief missing (the real observed drop)
#    -> breach, exit 1, loud banner naming the missing day.
fixture \
  "2026-11-28 aaa1111aa research: 2026-11-28 brief" \
  "2026-11-29 bbb2222bb research: 2026-11-29 brief" \
  "2026-11-30 ccc3333cc research: 2026-11-30 brief" \
  "2026-12-01 ddd4444dd research: 2026-12-01 brief" \
  "2026-12-02 eee5555ee research: 2026-12-02 brief" \
  "2026-12-04 ggg7777gg research: 2026-12-04 brief — 16 merged PRs"
if run >/dev/null 2>"$ERR"; then fail "missing-day gap must exit non-zero"; fi
grep -q "RESEARCH-LAND SILENT BREAK SUSPECTED" "$ERR" || fail "breach banner missing"
grep -q "2026-12-03" "$ERR" || fail "missing day 2026-12-03 not named in banner"

# 3. JSON reflects the breach and records per-day last SHA.
OUT=$(run --json 2>/dev/null || true)
echo "$OUT" | jq -e '.breached == true and .gapCount == 1 and (.missingDays == ["2026-12-03"])' \
  >/dev/null || fail "json breach fields wrong: $OUT"
echo "$OUT" | jq -e '.ledger | length == 7' >/dev/null || fail "ledger must have 7 days"
echo "$OUT" | jq -e '.ledger[] | select(.day=="2026-12-04") | .lastRoutineSha == "ggg7777gg"' \
  >/dev/null || fail "per-day last SHA not recorded"
echo "$OUT" | jq -e '.ledger[] | select(.day=="2026-12-03") | .missing == true and .count == 0' \
  >/dev/null || fail "missing day not flagged in ledger"

# 4. Multiple commits same day -> last SHA = newest (first in newest-first log).
fixture \
  "2026-11-28 aaa1111aa research: 2026-11-28 brief" \
  "2026-11-29 bbb2222bb research: 2026-11-29 brief" \
  "2026-11-30 ccc3333cc research: 2026-11-30 brief" \
  "2026-12-01 ddd4444dd research: 2026-12-01 brief" \
  "2026-12-02 eee5555ee research: 2026-12-02 brief" \
  "2026-12-03 fff6666ff research: 2026-12-03 brief" \
  "2026-12-04 g04early0 research: 2026-12-04 brief (early)" \
  "2026-12-04 g04late00 research: 2026-12-04 brief (late re-land)"
OUT=$(run --json 2>/dev/null)
echo "$OUT" | jq -e '.ledger[] | select(.day=="2026-12-04") | .lastRoutineSha == "g04late00" and .count == 2' \
  >/dev/null || fail "same-day last-SHA should be the newest commit: $OUT"

# 5. Grace-today: today (12-05) empty must NOT trip a gap by default...
fixture \
  "2026-11-28 aaa1111aa research: 2026-11-28 brief" \
  "2026-11-29 bbb2222bb research: 2026-11-29 brief" \
  "2026-11-30 ccc3333cc research: 2026-11-30 brief" \
  "2026-12-01 ddd4444dd research: 2026-12-01 brief" \
  "2026-12-02 eee5555ee research: 2026-12-02 brief" \
  "2026-12-03 fff6666ff research: 2026-12-03 brief" \
  "2026-12-04 ggg7777gg research: 2026-12-04 brief"
run >/dev/null 2>&1 || fail "empty today under grace must exit 0"
#    ...but --no-grace-today with no 12-05 brief trips a gap (window 11-29..12-05).
if run --no-grace-today >/dev/null 2>"$ERR"; then
  fail "--no-grace-today with empty today must breach"
fi
grep -q "2026-12-05" "$ERR" || fail "--no-grace-today should flag 2026-12-05"

# 6. Pattern filter: a day whose ONLY commits are dispatcher chore(research):
#    commits is a gap (they are not research-land replay briefs).
fixture \
  "2026-11-28 aaa1111aa research: 2026-11-28 brief" \
  "2026-11-29 bbb2222bb research: 2026-11-29 brief" \
  "2026-11-30 ccc3333cc research: 2026-11-30 brief" \
  "2026-12-01 ddd4444dd research: 2026-12-01 brief" \
  "2026-12-02 eee5555ee research: 2026-12-02 brief" \
  "2026-12-03 ch03aaa00 chore(research): dispatcher 2026-12-03 20:32 — 0 claimed" \
  "2026-12-04 ggg7777gg research: 2026-12-04 brief"
if run >/dev/null 2>"$ERR"; then fail "chore(research) only day must be a gap"; fi
grep -q "2026-12-03" "$ERR" || fail "chore-only day 2026-12-03 should be flagged"
#    ...unless the pattern is widened to accept them.
run --pattern '^(research|chore\(research\)):' >/dev/null 2>&1 \
  || fail "widened pattern should accept chore(research) and clear the gap"

# 7. Usage: bad --days -> exit 64.
set +e
run --days 0 >/dev/null 2>&1; rc=$?
set -e
[ "$rc" = "64" ] || fail "--days 0 should exit 64, got $rc"
set +e
run --days abc >/dev/null 2>&1; rc=$?
set -e
[ "$rc" = "64" ] || fail "--days abc should exit 64, got $rc"

echo "research-land-monitor.test.sh: all 7 scenarios passed"

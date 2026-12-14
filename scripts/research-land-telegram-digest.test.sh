#!/usr/bin/env bash
# research-land-telegram-digest.test.sh — offline unit test for the Telegram
# digest composer. No network / bot token needed: drives the composer with a
# monitor-JSON fixture and exercises the dry-run / no-creds print paths only
# (it never POSTs). Sibling of research-land-monitor.test.sh.
# Run locally: `bash scripts/research-land-telegram-digest.test.sh`.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DIG="$HERE/research-land-telegram-digest.sh"

ERR="$(mktemp)"; OUT="$(mktemp)"
trap 'rm -f "$ERR" "$OUT"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

# A breach status object matching the real observed 2026-12-03 drop.
BREACH_JSON='{
  "ref":"origin/dev","pattern":"^research:",
  "windowStart":"2026-11-28","windowEnd":"2026-12-04","days":7,"graceToday":true,
  "today":"2026-12-05","todayLastRoutineSha":null,"todayCount":0,
  "ledger":[
    {"day":"2026-11-28","lastRoutineSha":"aaa1111aa","count":1,"missing":false},
    {"day":"2026-11-29","lastRoutineSha":"bbb2222bb","count":1,"missing":false},
    {"day":"2026-11-30","lastRoutineSha":"ccc3333cc","count":1,"missing":false},
    {"day":"2026-12-01","lastRoutineSha":"ddd4444dd","count":1,"missing":false},
    {"day":"2026-12-02","lastRoutineSha":"eee5555ee","count":1,"missing":false},
    {"day":"2026-12-03","lastRoutineSha":null,"count":0,"missing":true},
    {"day":"2026-12-04","lastRoutineSha":"ggg7777gg","count":1,"missing":false}
  ],
  "missingDays":["2026-12-03"],"gapCount":1,"breached":true
}'

CLEAN_JSON='{
  "ref":"origin/dev","pattern":"^research:",
  "windowStart":"2026-11-28","windowEnd":"2026-12-04","days":7,"graceToday":true,
  "today":"2026-12-05","todayLastRoutineSha":null,"todayCount":0,
  "ledger":[{"day":"2026-12-04","lastRoutineSha":"ggg7777gg","count":1,"missing":false}],
  "missingDays":[],"gapCount":0,"breached":false
}'

# 1. Breach + no creds (default env): composes, prints digest, exits 0, notes
#    it was not sent and how to provision creds.
env -u TELEGRAM_BOT_TOKEN -u TELEGRAM_CHAT_ID \
  bash "$DIG" >/dev/null 2>"$ERR" <<<"$BREACH_JSON" \
  || fail "breach + no creds must exit 0 (best-effort notify)"
grep -q "silent-drop alert" "$ERR" || fail "digest body missing"
grep -q "2026-12-03" "$ERR" || fail "missing day 2026-12-03 not in digest"
grep -q "MISSING" "$ERR" || fail "ledger MISSING marker not in digest"
grep -q "not sent" "$ERR" || fail "no-creds 'not sent' note missing"
grep -q "provision TELEGRAM_BOT_TOKEN" "$ERR" || fail "provisioning hint missing"

# 2. --dry-run ignores creds entirely and never sends.
TELEGRAM_BOT_TOKEN=xxx TELEGRAM_CHAT_ID=123 \
  bash "$DIG" --dry-run >/dev/null 2>"$ERR" <<<"$BREACH_JSON" \
  || fail "--dry-run must exit 0"
grep -q "dry-run" "$ERR" || fail "dry-run marker missing"
grep -q "not sent" "$ERR" || fail "dry-run 'not sent' note missing"

# 3. The secret token must NEVER appear in output (leak guard).
if grep -q "xxx" "$ERR"; then fail "bot token leaked into output"; fi

# 4. --json-file path works the same as stdin.
FIX="$(mktemp)"; printf '%s' "$BREACH_JSON" > "$FIX"
env -u TELEGRAM_BOT_TOKEN -u TELEGRAM_CHAT_ID \
  bash "$DIG" --json-file "$FIX" >/dev/null 2>"$ERR" \
  || fail "--json-file breach must exit 0"
grep -q "2026-12-03" "$ERR" || fail "--json-file digest missing the gap day"
rm -f "$FIX"

# 5. No breach -> no alert, exit 0, explicit note, and NO digest body.
env -u TELEGRAM_BOT_TOKEN -u TELEGRAM_CHAT_ID \
  bash "$DIG" >/dev/null 2>"$ERR" <<<"$CLEAN_JSON" \
  || fail "clean monitor JSON must exit 0"
grep -q "nothing to alert" "$ERR" || fail "clean-run note missing"
if grep -q "silent-drop alert" "$ERR"; then fail "must NOT compose a digest when no gap"; fi

# 6. Usage: non-JSON input -> exit 64.
set +e
echo "not json" | bash "$DIG" >/dev/null 2>&1; rc=$?
set -e
[ "$rc" = "64" ] || fail "non-JSON input should exit 64, got $rc"

# 7. Usage: valid JSON that is not a monitor status object -> exit 64.
set +e
echo '{"foo":1}' | bash "$DIG" >/dev/null 2>&1; rc=$?
set -e
[ "$rc" = "64" ] || fail "non-monitor JSON should exit 64, got $rc"

echo "research-land-telegram-digest.test.sh: all 7 scenarios passed"

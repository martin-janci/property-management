#!/usr/bin/env bash
# research-land-telegram-digest.sh — compose (and optionally send) a Telegram
# digest when research-land-monitor.sh reports a silent-drop gap.
#
# Why this script exists (pm-devops / research-land-workflow-silent-break):
#
#   research-land-monitor.sh already turns a missing-day gap into a LOUD, red CI
#   failure (exit 1). That red gate is the hard signal and MUST stay. But a red
#   scheduled-job on a read-only cadence monitor is easy to miss in the Actions
#   tab — nobody is watching `research-land-monitor.yml` at 09:00 UTC. This
#   script rotates the same alert into a second, push channel: a single
#   consolidated Telegram DIGEST message naming the window, the missing day(s),
#   and the per-day ledger, so a silent drop pages a human instead of only
#   reddening a tab.
#
#   It is a thin, pure composer around the monitor's JSON: it reads the monitor
#   status object (stdin or --json-file), builds one digest message, and either
#   prints it (--dry-run, or when no Telegram credentials are configured) or
#   POSTs it to the Telegram Bot API. It never fails the build on a Telegram
#   hiccup or a missing token — the red monitor gate owns go/no-go; this is a
#   best-effort notification. It performs NO git / repo / network reads of its
#   own beyond the single Telegram POST.
#
# Credentials (repo/org secrets — NOT in-repo; see workflow wiring):
#   TELEGRAM_BOT_TOKEN   bot token from @BotFather
#   TELEGRAM_CHAT_ID     target chat / channel id
#   When either is empty the script composes + prints the digest and exits 0
#   with a "not sent" note — so the in-repo path is fully exercised before any
#   secret is provisioned.
#
# Usage:
#   research-land-monitor.sh --json | research-land-telegram-digest.sh
#   research-land-telegram-digest.sh --json-file monitor.json --dry-run
#
# Flags:
#   --json-file <f>  read the monitor JSON from <f> instead of stdin
#   --dry-run        compose + print the digest; never POST (and ignore creds)
#   -h | --help      this help
#
# Exit codes:
#   0  — digest composed (and sent, or intentionally not sent). Always the
#        happy path for a breach: notification is best-effort.
#   0  — monitor JSON shows no breach: nothing to alert; prints a note.
#   64 — usage error / unparseable monitor JSON.
set -euo pipefail

JSON_FILE=""
DRY_RUN=0

die_usage() { echo "research-land-telegram-digest: $*" >&2; exit 64; }

while [ $# -gt 0 ]; do
  case "$1" in
    --json-file) JSON_FILE="$2"; shift 2;;
    --dry-run)   DRY_RUN=1; shift;;
    -h|--help)   sed -n '2,45p' "$0"; exit 0;;
    *)           die_usage "unknown arg: $1";;
  esac
done

command -v jq >/dev/null 2>&1 || die_usage "jq is required"

# --- read the monitor status object -----------------------------------------
if [ -n "$JSON_FILE" ]; then
  [ -r "$JSON_FILE" ] || die_usage "--json-file not readable: $JSON_FILE"
  JSON="$(cat "$JSON_FILE")"
else
  JSON="$(cat)"
fi
[ -n "${JSON//[[:space:]]/}" ] || die_usage "empty monitor JSON on input"
jq -e . >/dev/null 2>&1 <<<"$JSON" || die_usage "input is not valid JSON"
jq -e 'has("breached") and has("missingDays") and has("ledger")' >/dev/null 2>&1 <<<"$JSON" \
  || die_usage "input is not a research-land-monitor status object"

BREACHED="$(jq -r '.breached' <<<"$JSON")"

if [ "$BREACHED" != "true" ]; then
  echo "research-land-telegram-digest: monitor reports no gap — nothing to alert." >&2
  exit 0
fi

# --- compose the digest ------------------------------------------------------
WINDOW_START="$(jq -r '.windowStart' <<<"$JSON")"
WINDOW_END="$(jq -r '.windowEnd' <<<"$JSON")"
DAYS="$(jq -r '.days' <<<"$JSON")"
REF="$(jq -r '.ref' <<<"$JSON")"
MISSING="$(jq -r '.missingDays | join(", ")' <<<"$JSON")"
GAP_COUNT="$(jq -r '.gapCount' <<<"$JSON")"

# Per-day ledger lines (plain text; no Markdown so no parse_mode escaping).
# Telegram caps a message at 4096 chars — the default 7-day ledger is tiny, but
# a very wide --days window could overflow, so cap the ledger at 30 lines and
# note the truncation. Missing days are ALWAYS listed in full above.
LEDGER="$(jq -r '
  .ledger[]
  | if .missing
    then "  \(.day)  MISSING    (0 routine commits)"
    else "  \(.day)  \(.lastRoutineSha[0:9])  (last of \(.count))"
    end
' <<<"$JSON")"
LEDGER_SHOWN="$(printf '%s\n' "$LEDGER" | head -n 30)"
LEDGER_TOTAL="$(printf '%s\n' "$LEDGER" | grep -c . || true)"
if [ "${LEDGER_TOTAL:-0}" -gt 30 ]; then
  LEDGER_SHOWN="$LEDGER_SHOWN
  … ($((LEDGER_TOTAL - 30)) more day(s) — see the CI job summary)"
fi

MESSAGE="$(cat <<EOF
🔴 research-land silent-drop alert

The research-land.yml replay skipped the daily .research/ brief on ${GAP_COUNT} day(s).
Every guard in that workflow fails SOFT (exit 0 + ::notice::), so a missing day
is otherwise invisible — the gap gets folded into a later, wider brief.

Window:      ${WINDOW_START} .. ${WINDOW_END} (${DAYS}d, ref ${REF})
Missing:     ${MISSING}

Per-day ledger:
${LEDGER_SHOWN}

Investigate:
  gh run list --workflow research-land.yml   # look for a ::notice:: skip or no run
  cross-check .research/state.json + lag-floor-guard.sh for that day
EOF
)"

# --- send, or print (dry-run / no creds) -------------------------------------
TOKEN="${TELEGRAM_BOT_TOKEN:-}"
CHAT="${TELEGRAM_CHAT_ID:-}"

print_digest() {
  echo "----- research-land telegram digest ($1) -----"
  printf '%s\n' "$MESSAGE"
  echo "----- end digest -----"
}

if [ "$DRY_RUN" -eq 1 ]; then
  print_digest "dry-run" >&2
  echo "research-land-telegram-digest: --dry-run, not sent." >&2
  exit 0
fi

if [ -z "$TOKEN" ] || [ -z "$CHAT" ]; then
  print_digest "not sent — TELEGRAM_BOT_TOKEN / TELEGRAM_CHAT_ID not configured" >&2
  echo "research-land-telegram-digest: Telegram creds absent — composed but not sent." >&2
  echo "research-land-telegram-digest: provision TELEGRAM_BOT_TOKEN + TELEGRAM_CHAT_ID repo secrets to enable the push channel." >&2
  exit 0
fi

command -v curl >/dev/null 2>&1 || die_usage "curl is required to send"

# Construct the URL from the secret in-process; never echo it (keeps the token
# out of any set -x / CI log). --data-urlencode safely encodes the digest body.
if curl -sS --fail-with-body -X POST \
      "https://api.telegram.org/bot${TOKEN}/sendMessage" \
      --data-urlencode "chat_id=${CHAT}" \
      --data-urlencode "disable_web_page_preview=true" \
      --data-urlencode "text=${MESSAGE}" \
      >/dev/null; then
  echo "research-land-telegram-digest: digest sent to chat ${CHAT}." >&2
  exit 0
else
  # Best-effort: a Telegram outage MUST NOT mask the red monitor gate. Report
  # and exit 0; the scheduled workflow fails the job on the monitor RC anyway.
  echo "research-land-telegram-digest: WARN — Telegram send failed; the red monitor gate remains the hard signal." >&2
  print_digest "send failed — printed instead" >&2
  exit 0
fi

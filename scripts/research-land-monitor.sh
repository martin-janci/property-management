#!/usr/bin/env bash
# research-land-monitor.sh — detect a SILENT BREAK in the research-land.yml
# replay by watching the per-day cadence of routine commits on `dev`.
#
# Why this script exists (pm-devops / research-land-workflow-silent-break):
#
#   `.github/workflows/research-land.yml` replays the research routine's
#   `.research/` commit from each `claude/*` session-branch push onto `dev`.
#   EVERY safety guard in that workflow fails *soft* — a skipped scope guard,
#   a non-`research:` subject, a cherry-pick conflict, or a never-fired push
#   all end in `exit 0` + a `::notice::` log line and NO commit on dev. That is
#   the right call for one run (never force-push), but it means the workflow
#   can stop landing the daily brief for a whole day and nobody notices: the
#   next day's run just folds the missed day into one wider catch-up brief
#   (same silent-catch-up failure mode lag-floor-guard.sh guards for the
#   routine cursor). Observed: `dev` carried a `research:` brief every day
#   2026-11-27..2026-12-05 EXCEPT 2026-12-03, which got absorbed into the
#   2026-12-04 brief (16 merged PRs vs. the next day's 0) — a textbook silent
#   drop.
#
#   This monitor is the missing alarm. It reads `dev` git history, buckets the
#   routine commits by calendar day (UTC), records the LAST routine-commit SHA
#   per day, and fails LOUDLY (exit 1) when any day in the checked window had
#   ZERO routine commits — a missing-day gap. Pair it with the scheduled
#   `research-land-monitor.yml` workflow so a silent break turns into a red,
#   visible CI failure instead of an invisible no-op.
#
#   It is READ-ONLY: it never pushes, never writes repo state, never touches
#   `.research/` — it only reads commit metadata and reports.
#
# What counts as a "routine commit":
#   A commit on the monitored ref whose SUBJECT matches --pattern
#   (default `^research:` — exactly the subjects research-land.yml Guard 2
#   lets land). This is the daily brief the replay is responsible for.
#
# Usage:
#   scripts/research-land-monitor.sh                  # ledger on stderr; exit 1 on a gap
#   scripts/research-land-monitor.sh --json           # status object to stdout
#   scripts/research-land-monitor.sh --days 14        # widen the checked window
#   scripts/research-land-monitor.sh --ref origin/dev # ref to scan (default origin/dev)
#   scripts/research-land-monitor.sh --pattern '^(research|chore\(research\)):'
#   scripts/research-land-monitor.sh --no-grace-today # also gap-check today
#
# Offline test injection:
#   COMMITS_FILE   — tab-separated `YYYY-MM-DD<TAB>SHA<TAB>SUBJECT` lines,
#                    newest-first, used instead of `git log` (pre-filtered by
#                    date range is NOT required; the script windows them).
#   NOW_EPOCH      — overrides the clock (unix seconds, UTC) for "today".
#
# Exit codes:
#   0  — every gap-checked day had >=1 routine commit (risk dormant).
#   1  — at least one missing-day gap (suspected silent break). Loud banner.
#   64 — usage error / unresolvable ref / unparseable input.
set -euo pipefail

REF="${REF:-origin/dev}"
PATTERN="${PATTERN:-^research:}"
DAYS="${DAYS:-7}"
GRACE_TODAY=1
EMIT_JSON=0

die_usage() { echo "research-land-monitor: $*" >&2; exit 64; }

while [ $# -gt 0 ]; do
  case "$1" in
    --ref)            REF="$2"; shift 2;;
    --pattern)        PATTERN="$2"; shift 2;;
    --days)           DAYS="$2"; shift 2;;
    --no-grace-today) GRACE_TODAY=0; shift;;
    --json)           EMIT_JSON=1; shift;;
    -h|--help)        sed -n '2,45p' "$0"; exit 0;;
    *)                die_usage "unknown arg: $1";;
  esac
done

command -v jq >/dev/null 2>&1 || die_usage "jq is required"
case "$DAYS" in ''|*[!0-9]*) die_usage "--days must be a positive integer, got '$DAYS'";; esac
[ "$DAYS" -ge 1 ] || die_usage "--days must be >= 1"

NOW="${NOW_EPOCH:-$(date -u +%s)}"

# --- date helpers (GNU date, BSD date fallback — same shim as lag-floor-guard) --
epoch_to_day() {  # unix secs -> YYYY-MM-DD (UTC)
  date -u -d "@$1" +%Y-%m-%d 2>/dev/null || date -u -r "$1" +%Y-%m-%d 2>/dev/null || echo "?"
}
day_to_epoch() {  # YYYY-MM-DD -> unix secs at 00:00:00 UTC
  date -u -d "$1 00:00:00" +%s 2>/dev/null \
    || date -u -j -f "%Y-%m-%d %H:%M:%S" "$1 00:00:00" +%s 2>/dev/null \
    || echo ""
}

TODAY_DAY="$(epoch_to_day "$NOW")"
TODAY_EPOCH="$(day_to_epoch "$TODAY_DAY")"
[ -n "$TODAY_EPOCH" ] || die_usage "could not compute today's date from NOW=$NOW"

# Last gap-checkable day: yesterday if we grace today (the brief may not have
# landed yet), else today. The window is the DAYS days ending there.
if [ "$GRACE_TODAY" -eq 1 ]; then
  LAST_EPOCH=$(( TODAY_EPOCH - 86400 ))
else
  LAST_EPOCH="$TODAY_EPOCH"
fi
START_EPOCH=$(( LAST_EPOCH - (DAYS - 1) * 86400 ))
START_DAY="$(epoch_to_day "$START_EPOCH")"
LAST_DAY="$(epoch_to_day "$LAST_EPOCH")"

# --- collect routine commits: DAY<TAB>SHA<TAB>SUBJECT, newest-first ----------
raw_log() {
  if [ -n "${COMMITS_FILE:-}" ]; then
    [ -r "$COMMITS_FILE" ] || die_usage "COMMITS_FILE not readable: $COMMITS_FILE"
    cat "$COMMITS_FILE"
  else
    git rev-parse --verify --quiet "${REF}^{commit}" >/dev/null \
      || die_usage "ref not found: $REF (fetch it first, e.g. git fetch origin dev)"
    # Fetch a generous slab of history (window + buffer) and bucket by UTC day.
    local since; since="$(epoch_to_day "$(( START_EPOCH - 3 * 86400 ))")"
    TZ=UTC git log "$REF" --no-merges \
      --since="${since} 00:00:00" \
      --date=format-local:'%Y-%m-%d' \
      --format='%ad%x09%H%x09%s'
  fi
}

# Filter to routine commits (subject matches PATTERN) and keep only those whose
# day falls inside [START_DAY .. LAST_DAY]. Emit DAY<TAB>SHA.
declare -A LAST_SHA_FOR_DAY   # day -> last (newest) sha seen that day
declare -A COUNT_FOR_DAY      # day -> count

while IFS=$'\t' read -r day sha subject; do
  [ -n "${day:-}" ] || continue
  # subject must match the routine pattern
  printf '%s' "$subject" | grep -Eq "$PATTERN" || continue
  d_epoch="$(day_to_epoch "$day")"
  [ -n "$d_epoch" ] || continue
  [ "$d_epoch" -ge "$START_EPOCH" ] && [ "$d_epoch" -le "$LAST_EPOCH" ] || continue
  # newest-first input: first SHA seen for a day is that day's LAST commit.
  if [ -z "${LAST_SHA_FOR_DAY[$day]:-}" ]; then
    LAST_SHA_FOR_DAY[$day]="$sha"
  fi
  COUNT_FOR_DAY[$day]=$(( ${COUNT_FOR_DAY[$day]:-0} + 1 ))
done < <(raw_log)

# --- walk the window day by day, build ledger + missing-day list -------------
MISSING_DAYS=()
LEDGER_LINES=()
JSON_DAYS="[]"
cur="$START_EPOCH"
while [ "$cur" -le "$LAST_EPOCH" ]; do
  day="$(epoch_to_day "$cur")"
  sha="${LAST_SHA_FOR_DAY[$day]:-}"
  cnt="${COUNT_FOR_DAY[$day]:-0}"
  if [ -z "$sha" ]; then
    MISSING_DAYS+=("$day")
    LEDGER_LINES+=("  $day   MISSING        (0 routine commits)")
  else
    LEDGER_LINES+=("  $day   ${sha:0:9}   (last of $cnt routine commit(s))")
  fi
  JSON_DAYS="$(jq -c \
    --arg day "$day" --arg sha "$sha" --argjson cnt "$cnt" \
    '. + [{day:$day, lastRoutineSha:(if $sha=="" then null else $sha end), count:$cnt, missing:($sha=="")}]' \
    <<<"$JSON_DAYS")"
  cur=$(( cur + 86400 ))
done

GAP_COUNT=${#MISSING_DAYS[@]}
BREACHED=0
[ "$GAP_COUNT" -gt 0 ] && BREACHED=1

# today's status (informational — never a gap when graced)
TODAY_SHA="${LAST_SHA_FOR_DAY[$TODAY_DAY]:-}"
TODAY_CNT="${COUNT_FOR_DAY[$TODAY_DAY]:-0}"

if [ "$EMIT_JSON" -eq 1 ]; then
  MISSING_JSON="$(printf '%s\n' "${MISSING_DAYS[@]:-}" | jq -R 'select(length>0)' | jq -cs '.')"
  jq -cn \
    --arg ref "$REF" --arg pattern "$PATTERN" \
    --arg start "$START_DAY" --arg last "$LAST_DAY" --arg today "$TODAY_DAY" \
    --argjson days "$DAYS" --argjson grace "$GRACE_TODAY" \
    --argjson breached "$BREACHED" --argjson gaps "$GAP_COUNT" \
    --argjson ledger "$JSON_DAYS" --argjson missing "$MISSING_JSON" \
    --arg todaysha "$TODAY_SHA" --argjson todaycnt "$TODAY_CNT" \
    '{ref:$ref, pattern:$pattern, windowStart:$start, windowEnd:$last,
      days:$days, graceToday:($grace==1), today:$today,
      todayLastRoutineSha:(if $todaysha=="" then null else $todaysha end), todayCount:$todaycnt,
      ledger:$ledger, missingDays:$missing, gapCount:$gaps,
      breached:($breached==1)}'
fi

# --- human report (stderr) ---------------------------------------------------
{
  echo "research-land-monitor: ref=$REF pattern='$PATTERN'"
  echo "  window: $START_DAY .. $LAST_DAY  ($DAYS day(s), grace-today=$GRACE_TODAY, today=$TODAY_DAY)"
  echo "  per-day last-routine-commit SHA:"
  for line in "${LEDGER_LINES[@]}"; do echo "$line"; done
  if [ "$GRACE_TODAY" -eq 1 ]; then
    if [ -n "$TODAY_SHA" ]; then
      echo "  (today $TODAY_DAY: ${TODAY_SHA:0:9}, $TODAY_CNT commit(s) — graced, not gap-checked)"
    else
      echo "  (today $TODAY_DAY: none yet — graced, not gap-checked)"
    fi
  fi
} >&2

if [ "$BREACHED" -eq 1 ]; then
  {
    echo "####################################################################"
    echo "# RESEARCH-LAND SILENT BREAK SUSPECTED — $GAP_COUNT missing-day gap(s)."
    echo "#"
    echo "# No routine commit (subject '$PATTERN') landed on '$REF' for:"
    for d in "${MISSING_DAYS[@]}"; do echo "#     $d"; done
    echo "#"
    echo "# research-land.yml replays the daily .research/ brief from each"
    echo "# claude/* session-branch push. Every guard in it fails SOFT (exit 0,"
    echo "# ::notice::), so a missing day means the replay silently no-op'd:"
    echo "# a skipped scope/subject guard, a cherry-pick conflict, or a push"
    echo "# that never fired the workflow — and the gap gets absorbed into a"
    echo "# later wider brief, hiding the break."
    echo "#"
    echo "# ACTION:"
    echo "#   1. Check the research-land.yml runs for the missing day(s):"
    echo "#      gh run list --workflow research-land.yml"
    echo "#      Look for a ::notice:: skip (outside-scope / non-research-subject"
    echo "#      / cherry-pick conflict) or NO run at all (push never fired)."
    echo "#   2. Confirm the cloud routine scheduler actually ran that day"
    echo "#      (cross-check .research/state.json + lag-floor-guard.sh)."
    echo "#   3. If a brief was genuinely skipped, land it manually or let the"
    echo "#      next run reconcile, then re-run this monitor to confirm green."
    echo "####################################################################"
  } >&2
  exit 1
fi

echo "research-land-monitor: ok — $DAYS consecutive day(s) each landed a routine commit (no silent drop)." >&2
exit 0

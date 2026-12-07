# Project state — 2026-12-07

## Exec summary

Zero merges in the last ~24h — the merge pipeline stays wedged on the same
duplicate migration 00252 + yanked `pin-project-lite 0.2.17` block from
yesterday. Today's clean unblocker is **PR #4024**
(`mergeable_state=clean`, +2/-2): it renames `00252_automation_engine.sql → 00254`
and bumps the lockfile. It supersedes the earlier attempts #4006 (closed),
#4023 (closed 2026-12-07 00:38), and the still-open stale duplicates #4018 /
#4019. Dev-push gate on dev HEAD is green, so the block is strictly per-PR
CI. Dispatcher state: **7 active assignments** (6 in `review`, 1 quarantined)
all waiting on CI.

Secondary: PR **#4010** (voice-webhook RLS no-release-on-error) remains the
next security gate once CI is unblocked. PR **#3987** (sprint-status
counters) remains quarantined after 3 auto-rebase attempts — reviewer
verdict was approve, so a hand merge is viable.

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (day ~17; delivery sprint
  closed 2026-11-21)
- Workstreams:
  - **modules-under-watch** in-progress — 2/6 (reports, vote shipped;
    sso / financial / lease / llm_document remain)
  - **quarantine-burn-down** in-progress — 3/201 recorded → registry
    **195** rows; **74 days** to 2027-02-19
  - **mobile-native-backlog** nominally **blocked 0/4** — disposition
    drift still open (#2652 + #2966 closed on GitHub; sprint-status still
    `blocked`); pm-devops owns
- Epics: 1/3 workstreams `done`

## Shipped since last run

- Nothing merged since 2026-12-06T04:14Z. Three CI-unblock hotfix PRs
  accumulated instead: #4018 (stale, 24h old), #4019 (22h), and the
  current clean candidate #4024 (2h old). Earlier attempts #4006 and #4023
  closed unmerged.

## What's next (top 5 from roadmap)

1. **Merge PR #4024** — the only clean unblocker today.
2. Verify `_sqlx_migrations` state in dev/staging before the merge.
3. After #4024 merges, close PRs #4018, #4019 and run a dispatcher sweep.
4. Shepherd PR #4010 (voice-webhook RLS) through as the first merge after.
5. Add a CI lint on duplicate migration prefixes (#3996 class of defect).

## Blockers

- **Backend CI on every PR (#3996)** — dev HEAD still has both 00252 files
  and pins pin-project-lite 0.2.17. #4024 is `mergeable_state=clean`;
  #4018/#4019 are stale. Owner: pm-devops.
- **PR #3987 (sprint-status counters)** — quarantined since 2026-12-02,
  reviewer verdict was approve. Needs a manual rebase. Owner: pm-scrum-master.
- **PR #4010 (voice-webhook RLS not released on error)** — security-sensitive,
  open, cannot merge until CI is unblocked. Owner: pm-security.

## Role focus today

- `pm-scrum-master` (always-on) — delivery-pipeline unblock synthesis.
- `pm-data` — schema integrity + reporting correctness lens; 00252 reconcile
  backfill semantics; portfolio-analytics KPI catalog gap; 100-row silent
  pagination cap.

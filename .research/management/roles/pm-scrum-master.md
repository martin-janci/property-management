# pm-scrum-master — 2026-12-07

> Always-on (every rotation).

## Summary

Zero merges in the last ~24h. Per-PR backend CI stays wedged because dev still
has two 00252 migrations (`00252_automation_engine.sql` + `00252_reconcile_portfolio_trends_and_comparisons.sql`)
and still locks `pin-project-lite 0.2.17` (yanked). Hotfix **#4024**
(`mergeable_state=clean`, +2/-2: migration rename to 00254 + lockfile bump) is
the only viable unblocker. Dev-push gate on dev HEAD is green, so the block is
on PR CI only — but every open PR inherits it.

## Shipped since last run

- Nothing merged since 2026-12-06T04:14Z.

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine
  Burn-down, Mobile-native Backlog (day ~17). Delivery sprint closed 2026-11-21.
- Epics: 1/3 workstreams done.

## Blockers

- **Backend CI on every PR (#3996)** — dev HEAD e084faf still has duplicate 00252
  migrations and pins pin-project-lite 0.2.17. #4024 is the only candidate;
  #4018 and #4019 are stale duplicates with unknown mergeability; #4023 and the
  earlier #4006 did not land. Owner: pm-devops.
- **PR #3987 (sprint-status counters)** — quarantined since 2026-12-02 after
  3 rebase attempts; reviewer verdict was approve. Needs a manual rebase.
  Owner: pm-scrum-master.
- **7 active dispatcher assignments (6 in review, 1 quarantined)** — all
  depend on backend CI turning green. Dispatcher shows 0 merges for several
  runs. Owner: dispatcher / pm-devops.
- **PR #4010 (voice-webhook RLS not released on error)** — security-sensitive
  and open. Cannot merge until CI is unblocked. Owner: pm-security.

## Next actions

- **[high]** Merge PR #4024 — renames 00252_automation_engine → 00254 and
  bumps pin-project-lite 0.2.17 → 0.2.19. The only viable unblocker today.
- **[high]** After #4024 merges, close PRs #4018 and #4019 as superseded.
- **[high]** Verify `_sqlx_migrations` state in dev/staging before merge.
- **[high]** Trigger a dispatcher rebase+merge sweep across the 6 review-state
  PRs once CI is green; land #4010 (voice-webhook RLS) first.
- **[medium]** Manually rebase quarantined PR #3987.

## Risks

- Merge pipeline stays wedged — #4024 could itself fail PR CI if required
  checks evaluate against a base that still has the duplicate migration.
  Mitigation: admin-override merge if red only because of the bug it fixes.
- Renumbering a migration that environments already applied causes sqlx
  version/checksum mismatch. Mitigation: confirm applied versions, or use an
  idempotent forward migration.
- Several overlapping hotfix PRs (#4006, #4018, #4019, #4023, #4024) pick
  different numbers and risk re-collision. Mitigation: single owner + close
  duplicates right after #4024 merges.

## Open questions

- Is the dev-push gate green because it runs a different path (without
  migration-uniqueness check), or because the duplicate is tolerated in push
  CI? Workflow files not opened this pass.
- Does #4024 touch the migration, or only the lockfile? Verified: file rename
  00252_automation_engine.sql → 00254_automation_engine.sql, status "renamed"
  in the PR file list, plus Cargo.lock.
- Why did #4006 and #4023 not land? The reason is not in current sources.

## Role focus

Delivery-pipeline unblock. Order of work: land #4024 → close duplicate hotfix
PRs → dispatcher sweep → #4010 first → resume modules-under-watch + quarantine
burn-down.

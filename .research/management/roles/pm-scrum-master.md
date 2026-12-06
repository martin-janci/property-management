# pm-scrum-master — 2026-12-06

> Always-on (every rotation).

## Summary

Two PRs merged this run — `#4014` (NavButton zero-badge guard,
mobile-rn hardening) and `#4012` (pm-devops research-land replay
7-day cadence monitor); issue `#4017` closed as a dup of #3996.
Two live blockers remain: **PR #4006** (dup migration 00252 +
yanked pin-project-lite) still unmerged at age 3d, keeping
`backend.yml` red on `dev`; **PR #4010** (voice-webhook RLS
no-release-on-error) is the new security gate surfaced this run.
Hardening sprint unchanged: modules-under-watch 2/6, quarantine
3/201 (195 rows left; 74 days).

## Next actions

- **[high]** Merge PR #4006 — unblocks every backend PR on `dev`.
- **[high]** Shepherd PR #4010 through merge (pair pm-security review
  with pm-qa panic-path test).
- **[high]** Supervise the #3794 fire-and-forget report/automation
  workers (JoinSet + log-on-abort + health counter + restart
  policy) — #3996 follow-up.
- **[medium]** Continue watch-module decomposition — sso / financial
  / lease / llm_document, one per PR.
- **[medium]** Batch-triage stalled dependabot PRs.

## Risks

- **`backend.yml` red until #4006 merges** — every backend PR inherits
  the failure. Mitigation: merge #4006 today. High / high.
- **Quarantine burn-down pace lags deadline** — ≈3 rows / 10 days vs
  195 rows / 74 days. Mitigation: pm-qa weekly slice plan. Medium /
  high.
- **Mobile-native disposition drift unresolved** — Track 3 blocked
  despite upstream closures. Medium / medium.

## Open questions

- Should a repo-wide RAII guard for RLS release be fast-tracked as a
  cross-cutting PR or applied route-by-route?

## Decisions needed

- Timeline for the pm-security quarantine burn-down slice — owner:
  pm-qa.

## Shipped since last run

- `#4014` code-review-mobile-rn-navbutton-zero-badge
- `#4012` pm-devops-monitor-research-land-replay
- `#4017` closed (dup of #3996)

## Sprint progress

- Sprint: Hardening & Refactor
- Workstreams done: 1/3 (none fully done; 2/6 + 3/201 + blocked)
- Epics done / total (as reported in the delivery digest flattening):
  `done=1`, `total=3`.

## Blockers

- `#4006` (backend.yml wedge, age 3d) — owner pm-backend / shepherded
  by pm-scrum-master.
- `#4010` (voice-webhook RLS release-on-error security gate) — owner
  pm-security.
- Mobile-native Track 3 disposition — owner pm-devops.

# Project state — 2026-12-06

## Exec summary

Light run — **2 PRs merged** since last routine (both small, defensive):
`#4014` guards NavButton against zero badges (mobile-rn hardening), and
`#4012` lands the 7-day `pm-devops-monitor-research-land-replay` cadence
monitor. The two live blockers unchanged from yesterday's digest:
**PR #4006** (`fix(db): resolve duplicate migration version 00252 + bump
yanked pin-project-lite`) must merge to turn `backend.yml` green on `dev`
(now 3 days old, inherited by every backend PR); **PR #4010**
(api-handlers voice-webhook RLS no release on error) is the new
security-sensitive open item surfaced this run — the RLS connection
must release on **both** `Err` and panic paths or tenant context leaks
to the next pooled borrower. Issue **#4017** (backend CI wedged by
duplicate migration 00252) closed as a dup of #3996 — the
`#4006` merge is the fix.

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (day 16)
- Workstreams:
  - **modules-under-watch** in-progress — 2/6 (reports, vote; sso /
    financial / lease / llm_document remain)
  - **quarantine-burn-down** in-progress — 3/201 recorded → registry
    **195** rows; **74 days** to 2027-02-19
  - **mobile-native-backlog** nominally **blocked 0/4** — disposition
    drift still open (#2652 + #2966 closed on GitHub; sprint-status
    still `blocked`); pm-devops owns
- Epics: 1/3 workstreams `done`

## Shipped since last run

- **#4014** `code-review-mobile-rn-navbutton-zero-badge` — guards NavButton
  from rendering a zero badge (mobile-rn frontend hardening).
- **#4012** `pm-devops-monitor-research-land-replay` — 7-day cadence
  monitor + workflow for the research-land replay watch.
- **#4017** closed (dup of #3996) — backend CI wedge; actual fix is #4006.

## What's next (top 5)

- [high] Merge PR #4006 to clear the duplicate migration 00252 + yanked
  `pin-project-lite` pin (#3996) — owner: pm-scrum-master
- [high] Shepherd PR #4010 (voice-webhook RLS no release on error)
  through merge — owner: pm-security
- [high] Audit the fire-and-forget `tokio::spawn` report/automation
  workers from PR #3794 for tenant-context propagation (#3996 follow-up,
  security angle) — owner: pm-security
- [high] Supervise the fire-and-forget report/automation workers from
  PR #3794 (JoinSet + log-on-abort + health counter + restart policy)
  — owner: pm-scrum-master
- [high] Continue watch-module decomposition — sso / financial / lease
  / llm_document, one per PR — owner: pm-backend

## Blockers

- **`backend.yml` red on `dev` until #4006 merges** — every backend PR
  inherits the failure; age 3d (owner: pm-backend)
- **PR #4010 open (RLS release-on-error)** — security gate; cross-tenant
  context leak risk on the webhook panic/error path until merged
  (owner: pm-security)
- **Mobile-native KMP track** — nominal `blocked`; disposition decision
  still owed (owner: pm-devops)

## Role focus today

- **pm-scrum-master** — run every rotation; today's synthesis above
- **pm-security** — rotation role this run (11 days overdue; last run
  2026-11-25). Focus: #4010 shepherd + #3794 worker tenant-context audit
  + plan the 2 security-owned quarantine rows
- **pm-backend** — last run 2026-12-01 (5d ago)
- **pm-frontend** — last run 2026-12-02 (4d ago)
- **pm-qa** — last run 2026-12-04 (2d ago)
- **pm-tech-lead** — last run 2026-11-30 (6d ago)
- **pm-data** — last run 2026-11-28 (8d ago)
- **pm-integration** — last run 2026-11-29 (7d ago)
- **pm-devops** — last run 2026-12-05 (1d ago)

## Per-role summary (this run)

- **pm-scrum-master:** 2 merged PRs (`#4014` NavButton zero-badge guard,
  `#4012` research-land replay monitor); #4017 closed as dup of #3996.
  Two live blockers: #4006 (backend CI, age 3d) and #4010 (RLS release
  security gate). Hardening sprint unchanged: modules-under-watch 2/6,
  quarantine 3/201 (195 rows left; 74 days to 2027-02-19). Mobile-native
  disposition drift still open.
- **pm-security:** The security-sensitive item of the cycle is **#4010**
  (api-handlers voice-webhook RLS no release on error) — must release
  the RLS connection on **panic AND Err**, not only Err; a panicked
  future returning an un-cleared connection to the pool is a
  cross-tenant leak. Pair with pm-qa's panic-path assertion test
  (pm-qa-4010-voice-webhook-rls-release-test-2026-12-04). Companion
  audit: the fire-and-forget workers from **#3794** (#3996 follow-up)
  must each open their own RLS-scoped connection and call `set_local
  app.current_tenant / app.current_user` before the first query — any
  spawn site that inherits the parent request's handle is a
  cross-tenant leak surface. Separately, the **2 pm-security-owned
  quarantine rows** (RLS/penetration coverage) need a FIX+DELETE plan
  ahead of the 2027-02-19 deadline — 74 days.

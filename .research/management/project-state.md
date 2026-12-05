# Project state — 2026-12-05

## Exec summary

Quiet 24-h window — **zero application-code PRs merged** on `dev`; only
`.research/` dispatcher chore commits landed. One build-break fix is live and
urgent: **PR #4006** (`fix(db): resolve duplicate migration version 00252 +
bump yanked pin-project-lite`) must land to turn `backend.yml` green on
`dev`. Its predecessor **PR #4011** closed-not-merged (superseded). **Open
issue #3996** tracks both halves — the migration dup (fixed by #4006) and the
fire-and-forget `tokio::spawn` report/automation workers from PR #3794
(explicitly deferred). Separately, mobile-native Track 3 has a disposition
drift this run: tracking issues #2652 + #2966 are CLOSED on GitHub but
`sprint-status` still reads `blocked 0/4` — pm-devops decides this run.

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (day 15)
- Workstreams:
  - **modules-under-watch** in-progress — 2/6 (vote + reports decomposed;
    sso / financial / lease / llm_document remain)
  - **quarantine-burn-down** in-progress — 3/201 recorded → registry **195**
    rows (3 more burned since last sprint-status edit); **74 days** to
    2027-02-19
  - **mobile-native-backlog** nominally **blocked 0/4** — disposition drift
    this run (#2652 + #2966 closed on GitHub; sprint-status still `blocked`)
- Epics: 1/3 workstreams `done`

## Shipped since last run

- _(none)_ — 14 commits on `dev` in the last 24 h are all `chore(research):
  dispatcher …` on `.research/` paths; no application-code PRs merged.

## What's next (top 5)

- [high] Merge PR #4006 to clear the duplicate migration 00252 + yanked
  `pin-project-lite` pin (#3996) — owner: pm-scrum-master
- [high] Address #3996 follow-up: supervise the fire-and-forget
  report/automation workers from #3794 — owner: pm-scrum-master
- [high] Resolve mobile-native disposition drift (claim-smoke vs reopen
  #2652/#2966) — owner: pm-devops (dep: pm-tech-lead)
- [high] Add a CI migration-version uniqueness lint — owner: pm-qa (dep:
  pm-devops)
- [high] Continue watch-module decomposition — sso / financial / lease /
  llm_document, one per PR — owner: pm-backend

## Blockers

- **`backend.yml` red on `dev` until #4006 merges** — every backend PR
  inherits the failure (owner: pm-backend)
- **Mobile-native KMP track** — nominal `blocked`; disposition decision
  owed before any KMP backlog item can move (owner: pm-devops)

## Role focus today

- **pm-scrum-master** — run every rotation; today's synthesis above
- **pm-devops** — infra read: mobile-native disposition drift, quarantine
  burn-down slice for the 6 pm-devops-owned rows, research-land.yml replay
  watch
- **pm-backend** — last run 2026-12-01 (3d ago)
- **pm-frontend** — last run 2026-12-02 (3d ago)
- **pm-qa** — last run 2026-12-04 (1d ago)
- **pm-tech-lead** — last run 2026-11-30 (5d ago)
- **pm-security** — last run 2026-11-25 (10d ago)
- **pm-data** — last run 2026-11-28 (7d ago)
- **pm-integration** — last run 2026-11-29 (6d ago)

## Per-role summary (this run)

- **pm-scrum-master:** Quiet 24-h window; zero app-code merges. PR #4006 is
  the critical live item; worker supervision follow-up (#3996) is the
  deferred half. Hardening sprint on track: modules-under-watch 2/6,
  quarantine 3/201 (195 rows left; 74 days).
- **pm-devops:** CI green across the pipeline except `backend.yml`-red on
  `dev` (unblocks on #4006). 195 quarantine rows; pm-devops owns 6 directly.
  Mobile-native disposition drift surfaced as a new novel risk and action
  this run.

# Project state — 2026-12-04

## Exec summary

16 PRs merged since the last run (two days). The headline landings: #3794 shipped the full report-generation + workflow-automation engine end-to-end, and #3985 cleared 54 security/correctness fixes across 100 files from the 30-expert-review backlog. #3990 rebased + merged the long-stalled jsonwebtoken 10→11 bump, retiring #3444. A watch-module acknowledgement landed via #3997 (vote.rs split recorded against `modules-under-watch` → 2/6). The main new risk surface is #3996 — a build-breaking duplicate migration version 00252 plus fire-and-forget report/automation workers — and the already-open #4006 PR that fixes the migration half must land first.

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Workstreams:
  - modules-under-watch in-progress — **2/6** (#3988 vote.rs decomposition recorded via #3997; 4 modules remain: sso / financial / lease / llm_document)
  - quarantine burn-down in-progress — 3/201 (registry 198 rows, due 2027-02-19)
  - mobile-native blocked — 0/4 (cloud-runner KMP builds, #2652 / #2966)
- Epics: 1/3 done (same as previous run; Hardening is multi-sprint)

## Shipped since last run (16)

- #3794 feat(api-server): report generation + workflow automation engine (end-to-end)
- #3985 fix: 30 expert reviews — 54 security/correctness fixes + simplify (100 files, 19 tests)
- #3990 chore(backend): jsonwebtoken 10→11 (rebased dependabot #3444)
- #3991 move reality-portal inquiry IDOR tests to gated pool
- #3992 defer stalled ACC-05 reviews (#2555/#2559)
- #3993 reconcile ppt financial screen-maps with #3966
- #3994 flip mobile biome lint gate back to error (#3584)
- #3995 supervise reality-server alert workers
- #3997 record #3988 vote.rs split against `modules-under-watch`
- #3998 surface error state for CRM connections list
- #3999 surface error for rentals connections & guests
- #4003 record mobile i18n warn→error flip disposition + close #3676/#3677
- #4004 surface error state for feed-import list
- #4005 orphaned-base-aware rebase driver (dispatcher stall #3357 remainder)
- #4008 unify ppt-web core API base URL onto a single VITE_API_URL
- #4009 route building-detail m² unit through i18n

## What's next (top 5)

- [high] Merge PR #4006 to clear the build-breaking duplicate migration version 00252 and the yanked pin-project-lite pin (#3996) — owner: pm-scrum-master
- [high] Address #3996 follow-up: supervise the fire-and-forget report/automation workers from #3794 (JoinSet + log-on-abort + health counter + restart policy) — owner: pm-scrum-master
- [high] Add a CI migration-version uniqueness lint (grep `backend/migrations/` for duplicate four-digit prefixes) — prevents the #3996 dup 00252 class — owner: pm-qa (dep: pm-devops)
- [high] Author a worker-supervision contract test template for background tasks and require it for every new worker route — opened against #3794 workers first — owner: pm-qa
- [medium] Continue watch-module decomposition — sso / financial / lease / llm_document, one module per PR (template: #3988 vote.rs split) — owner: pm-backend (carried from 2026-12-02)

## Blockers

- **Mobile-native backlog (4 items)** (owner: pm-devops) — Cloud-runner KMP + swagger-ui egress unavailable (#2652, #2966). Nothing claimable until unblocked.
- **PR #4006 unmerged** (owner: pm-scrum-master) — Duplicate migration version 00252 is on main; `sqlx migrate` fails for local onboarding until this lands.
- **Stalled dependabot queue (6 PRs)** (owner: pm-scrum-master) — #3945 npm-minor (5d), #3832 cargo-minor (8d), #3830 gradle-minor (8d), #3831 sqlx (8d), #3634 kotlinx-serialization (15d), #4007 ktor (1d). Lockfile conflicts stack on top of each other.
- **Issue #4001 — stalled-pr #3987** (owner: pm-tech-lead) — The sprint-status counters/notes update PR has gone cold; no author movement.

## Role focus today

- pm-scrum-master (always): delivery synthesis + merge sequencing for #4006 and the #3996 follow-up
- pm-qa (rotating, idx 3): post-batch test coverage, CI pre-merge lints, quarantine burn-down cadence

## Per-role one-liners

- **pm-scrum-master:** post-merge wave (16 PRs / 2 days) cleared a lot of the review backlog but exposed a build-breaking migration duplicate (#3996) and a fire-and-forget worker pattern in #3794; sequence #4006 to merge, open supervisor work, then return to watch-module decomposition cadence.
- **pm-qa:** #3985 (54 fixes / 19 tests ≈ 0.35 tests/fix) and #3996 (dup 00252 reached main) both point at missing pre-merge CI checks; focus this run is a migration-uniqueness lint, a worker-supervision contract test, and a weekly quarantine burn-down slice plan.

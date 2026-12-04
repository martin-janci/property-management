# pm-scrum-master — 2026-12-04

## Summary

16 PRs merged in the 2-day window cleared a lot of the review backlog (headline: #3794 reports + automation engine, #3985 54-fix review-batch, #3990 jsonwebtoken bump). But the window also added two sharp risks: #3996 (build-breaking duplicate migration 00252 + fire-and-forget report/automation workers) and the open #4006 that fixes the migration half must land immediately.

## Shipped since last run

- #3794 feat(api-server): report generation + workflow automation engine (end-to-end)
- #3985 fix: 30 expert reviews — 54 security/correctness fixes + simplify (100 files, 19 tests)
- #3990 chore(backend): jsonwebtoken 10→11 (rebased dependabot #3444)
- #3991 move reality-portal inquiry IDOR tests to gated pool
- #3992 defer stalled ACC-05 reviews (#2555/#2559)
- #3993 reconcile ppt financial screen-maps with #3966
- #3994 mobile biome lint gate back to error (#3584)
- #3995 supervise reality-server alert workers
- #3997 record #3988 vote.rs split against `modules-under-watch`
- #3998 surface error state for CRM connections list
- #3999 surface error for rentals connections & guests
- #4003 record mobile i18n warn→error flip disposition + close #3676/#3677
- #4004 surface error state for feed-import list
- #4005 orphaned-base-aware rebase driver (dispatcher stall #3357 remainder)
- #4008 unify ppt-web core API base URL onto a single VITE_API_URL
- #4009 route building-detail m² unit through i18n

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Workstreams: modules-under-watch in-progress 2/6 (vote.rs decomposition recorded via #3997); quarantine burn-down in-progress 3/201 (198 rows remain, due 2027-02-19); mobile-native blocked 0/4
- Epics: 1/3 done

## Blockers

- mobile-native backlog (4 items) — owner: pm-devops — cloud-runner KMP + swagger-ui egress unavailable (#2652, #2966); 0/4 remains structurally unclaimable.
- PR #4006 — owner: pm-scrum-master — duplicate migration version 00252 is on main (#3996); `sqlx migrate` fails for local onboarding until this lands.
- stalled dependabot queue — owner: pm-scrum-master — #3945 npm-minor (5d), #3832 cargo-minor (8d), #3830 gradle-minor (8d), #3831 sqlx (8d), #3634 kotlinx-serialization (15d), #4007 ktor (1d); lockfile conflicts stack.
- gh-issue-4001 — owner: pm-tech-lead — stalled-pr #3987 (sprint-status counters/notes); no author movement.

## Next actions

- [high] Merge PR #4006 to clear the build-breaking duplicate migration 00252 and the yanked pin-project-lite pin (#3996) — owner: pm-scrum-master — DoD: #4006 merged, backend.yml green on main, #3996 referenced as closed.
- [high] Supervise the fire-and-forget report/automation workers from #3794 (JoinSet + log-on-abort + health counter + restart policy) — owner: pm-scrum-master — DoD: supervisor wrapper landed; contract test from pm-qa passing; #3996 workers half closed.
- [medium] Triage issue #4001 (stalled PR #3987) — owner: pm-scrum-master — DoD: author revived / reassigned / closed with a reopen-on-fresh-branch task.
- [medium] Batch-triage the 6 stalled dependabot PRs (merge, defer with note, or close) — owner: pm-scrum-master — DoD: each PR has an explicit disposition recorded in the PR body.
- [low] Verify sprint-status modules-under-watch counter reads 2/6 post-#3997 and watch-backend-repositories-vote is `done` — owner: pm-scrum-master — DoD: sprint-status.yaml inspected.

## Risks

- PR #4006 open while dup migration 00252 is on main — any dev-stack `sqlx migrate` fails (high / high) — mitigation: fast-track merge + ship migration-uniqueness lint.
- Report/automation workers from #3794 are fire-and-forget (#3996) — silent degradation (medium / high) — mitigation: supervisor contract required for every new worker route.
- Dependabot queue overflow — six bumps 1–15 days stalled, lockfile conflicts stack (medium / medium) — mitigation: scheduled batch triage day.
- Watch-module cadence — 2/6 at sprint day 13 of ~29 (medium / medium) — mitigation: fan the next 4 decompositions out to parallel owners.
- action-list in-progress backlog (36 rows) may be masking stalled dispatcher claims (low / medium) — mitigation: add a daily staleness scan for in-progress > 7 days.

## Open questions

- Does #4006 include the CI migration-uniqueness lint or only the fix? If only the fix, the pm-qa action to add the lint is still the merge-gate for closing #3996.
- Does the orphaned-base rebase driver from #4005 retire the earlier dispatcher-stall-3357 risk or just the last leg?
- Which sso/financial/lease/llm_document module gets the next decomposition PR — any parallelization planned or still strictly one-at-a-time?
- Are the four ACC-05 reviews deferred by #3992 going to a fresh reviewer or being descoped?

## Decisions needed

- Approve the supervisor model for #3794 workers as a merge-gate for every new background worker — owner: pm-tech-lead
- Disposition for ACC-05 stalled reviews deferred by #3992 (reassign / close / escalate) — owner: pm-scrum-master
- Adopt the CI migration-uniqueness lint as a required check — owner: pm-devops

# pm-scrum-master — 2026-12-18

## Summary

Delivery sprint (Epics 6/7A/8A/10A/10B/80) closed 2026-11-21. Active sprint is Hardening & Refactor — modules-under-watch + pm-backend quarantine burn-down (147 rows). All 49 stories in `coverage.json` are done; planning falls back to hardening items. 9 stalled migration-collision PRs are the main delivery drag.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 6/6 done

## Shipped since last run

- 30 PRs merged on dev (#4140–#4178)
- #4145 parallel-review fix sweep (15 code-review findings landed)
- #4161 pm-security cross-server FK sanitizer policy
- #4143 pm-data `NOT VALID` FK on `portfolio_trends.metric_name`
- #4167 lease_abstraction refactor (watch-item candidate)
- #4156 SSO cache invalidation on refresh
- #4155 favorite-alerts tests
- #4138 pm-security quarantine rows cleared
- #4130 announcement tests → gated CI Postgres lane (quarantine 157→147)

## Next actions

- **[high]** Rebase/renumber migrations on stalled PRs (#4006, #4018, #4019, #4024, #4025, #4028, #4031 + 2 story-2.5) — owner: pm-data — DoD: each merged/rebased/closed
- **[high]** Land 3 in-flight drafts: #4144 (pm-data pagination), #4179 (SSO extract), #4180 (ESIGN test-isolation) — owner: pm-backend — DoD: all three green and merged
- **[medium]** Continue quarantine burn-down via gated CI Postgres-lane batches — owner: pm-devops — DoD: registry below 147
- **[medium]** Split oversized sso/mod.rs + sso/tests.rs (9 touches this window) — owner: pm-tech-lead — DoD: modules decomposed; tests green; watch recorded
- **[low]** Reconcile sprint-status counters: add lease_abstraction (#4167) to watch items — owner: none — DoD: counters match merged PRs & live registry
- **[low]** Coverage scan — look for new stories (coverage.json 49/49 done) — owner: pm-qa — DoD: scan recorded or new gap list created

## Risks

- **Migration-collision recurrence** stalls PRs (high × medium) — mitigate via CI migration-uniqueness check + auto-renumber rebaser
- **Quarantine due date 2027-02-19** missed, 147 rows left (medium × high) — weekly burn target ~15 rows, batch PG-lane conversions
- **SSO churn hotspot** hides regressions (medium × medium) — finish #4179; decompose with test coverage held
- **Large sweep PRs** (#4145 +5837/-1681) reduce review depth (medium × medium) — follow parallel-review policy from #4159; cap PR size

## Open questions

1. Rebaser run for the 2 story-2.5 feat/acc PRs — their PR numbers?
2. Should lease_abstraction.rs be formally added to modules-under-watch?
3. Is mobile-native backlog (4 items, parked 2026-12-12) re-scoped next sprint?

## Decisions needed

- Close or re-author PRs stalled >14 days — owner: pm-scrum-master
- Automate migration renumbering in CI/rebaser — owner: pm-devops
- Weekly quarantine burn-down target — owner: pm-backend

## Blockers

- 9 stalled open PRs (migration-number collisions after concurrent merges; #4157 tracks)

# pm-scrum-master — 2026-12-14

## Summary

Steady 19-PR hardening cycle — 5 code-review retries landed on dev, three stalled dependabot re-lands cleared backlog (sqlx 0.9.1 #4113, cargo-minor-patch #4114, npm-minor-patch partial #4109), and mobile-locale parity was restored cs/de/en (#4098/#4101/#4102). Track-1 (modules under watch) saw a second SSO-tests seam carve (#4104 Path= extraction + #4103 SSO-callback error-mapping dedup) but the 2/6 counter stays put until sso.rs itself is split. Track-3 (mobile-native) is now formally rescoped-out per #4100 shepherd note.

## Next actions

1. **[high]** Shepherd the second domain-seam carve on routes/sso.rs (SSO callback persistence or session eviction) now that roles.rs + tests.rs dedup are both landed — dep: *pm-backend* — DoD: One behavior-preserving sso/<module>.rs extraction PR opened + reviewed; counter still 2/6 but sprint-status Track 1 note records the second seam
2. **[high]** Dispatch the dependabot pair #4116 (cargo-minor-patch) + #4110 (npm-minor-patch, remaining) through the 2-min auto-approve gate; keep one re-land plate per week on the burner — dep: *pm-devops* — DoD: Both PRs green on required workflows + auto-merged; no fresh stalled-review follow-up issue opened
3. **[high]** Open a sprint-status reconciliation note recording the quarantine registry drift (cadence.md example still prints total=198 pm-devops=6 but registry.toml is at 159 rows, pm-devops=0, pm-security=2, pm-backend=157) — dep: *pm-devops* — DoD: sprint-status.yaml current_sprint.workstreams.release-248-quarantine-burndown.items_completed reflects true delta; burndown-series.jsonl gets a 2026-12-14 row per owner
4. **[medium]** Mark the two mobile-native disposition action-list items done (track-3 rescope-out was formalized 2026-12-12 via decision note + PR #4100) — dep: *none* — DoD: pm-devops-mobile-native-disposition-decide-2026-12-05 + pm-tech-lead-re-evaluate-track-3-… moved to done; action-list.md regenerated
5. **[medium]** Watch open-PR aging — nothing older than 3 days in the dependabot pair; keep churn-driven refactor cadence (doc core.rs #4099, report-schedule RBAC #4105) steady — dep: *none* — DoD: No stalled-review follow-up issue filed this week
6. **[low]** Fold the sso/tests.rs multi-touch pattern into Track-1 notes as a 'test-deduplication seam' sub-pattern — one note, no new workstream — dep: *none* — DoD: sprint-status.yaml carries one line linking #4103 + #4104; no new counter stood up

## Risks

| Risk | P | I | Mitigation |
|---|---|---|---|
| SSO decomposition stalls at 'tests + error-mapping carved' — sso.rs module split is now 2 bites deep without a commit to the generation-vs-authentication seam | medium | medium | Pre-plan the next seam target in sprint-status Track-1 note before next cycle (SSO callback persistence most likely) |
| Quarantine registry drift (cadence says 198, registry.toml is 159) risks pm-devops over-reporting burn-down and masking the pm-backend long pole (157 rows) | high | medium | Reconcile sprint-status + cadence.md with actual registry today; schedule a weekly `check-quarantine-age.py --summary` dispatch as a dispatcher cron |
| Dependabot re-land cycle is swallowing dispatcher capacity — 3 stalled-review re-lands this cycle alone | medium | low | Tighten auto-approve-pr.yml to merge trusted-author dep groups once CI is green (if not already) |

## Open questions

- Should track-1 modules-under-watch count 'seam carves' as partial (0.5/1) to show incremental progress, or stay strictly binary?
- Does pm-devops want the quarantine-cadence cron to live on research-land.yml or as a separate workflow?

## Decisions needed

- Approve quarantine-cadence cron placement — owner: pm-devops
- Approve 'seam carve' partial-credit rule for Track-1 modules-under-watch counter — owner: pm-tech-lead
- Approve closing mobile-native-disposition + re-evaluate-track-3 open actions now that rescope is formalized — owner: pm-scrum-master

## Shipped since last run (for digest)

- #4118 code-review-ppt-web-ui-moderation-full-reload-nav-retry1 (client-side refetch)
- #4117 code-review-api-core-rng-expect-panic (propagate CSPRNG failure)
- #4115 refactor(api-server): extract spawn_background_worker into services/worker.rs
- #4114 stalled-review-pr-3832 re-land: cargo-minor-patch 8 bumps + sentry 0.49.6
- #4113 chore(deps): sqlx 0.9.0 → 0.9.1
- #4112 test(reality-server): share fixtures in agency import pagination suite
- #4111 refactor(api-server): centralize report-worker RLS cleanup
- #4109 chore(frontend): npm-minor-patch dep group (partial)
- #4108 code-review-reality-server-drainer-stub-silent-drop-retry1
- #4107 code-review-api-core-fcm-legacy-api-decommissioned-retry1 (require FCM v1 OAuth)
- #4106 test(UC-documents): guard DocumentSharePanel i18n regression
- #4105 refactor(api-server): dedup report-schedule RBAC + update validation
- #4104 refactor-reality-server-sso-tests-churn-2026-12-11 (dedup Path= extraction)
- #4103 refactor(reality-server): dedup SSO callback PM-call error mapping
- #4102 refactor(mobile): de.json locale parity
- #4101 refactor(mobile): en.json locale ordering
- #4100 docs(epic-sprint): shepherd mobile RN test-gap burn-down as parallel hardening axis
- #4099 refactor(api-server): dedup documents core.rs handlers
- #4098 fix(mobile): cs.json locale parity

## Sprint progress

- sprint: "Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down (Track 3 KMP rescoped-out 2026-12-12)"
- epics_done: 0 (workstreams)
- epics_total: 2 (active workstreams; Track-3 KMP rescoped-out)

## Blockers

- **Quarantine registry vs sprint-status drift (159 real rows vs 198 reported)** — cadence.md + sprint-status still print 2026-11-28 snapshot; pm-devops 6→0 + pm-backend 190→157 not reconciled — owner: pm-devops
- **Track-1 SSO decomposition momentum** — Two carves in without a dedicated sso.rs split PR; sso.rs itself unchanged — owner: pm-backend

# PPT Project State — 2026-12-14

<sub>Generated: 2026-12-14T04:05:00Z. Canonical sources: `sprint-status.yaml`, `coverage.json`, `action-list.json`.</sub>

## Executive summary

Steady 19-PR hardening cycle — 5 code-review retries landed on dev, three stalled dependabot re-lands cleared backlog (sqlx 0.9.1 #4113, cargo-minor-patch #4114, npm-minor-patch partial #4109), and mobile-locale parity was restored cs/de/en (#4098/#4101/#4102). Track-1 (modules under watch) saw a second SSO-tests seam carve (#4104 Path= extraction + #4103 SSO-callback error-mapping dedup) but the 2/6 counter stays put until sso.rs itself is split. Track-3 (mobile-native) is now formally rescoped-out per #4100 shepherd note.

## Sprint progress

- **Active sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down (Track 3 KMP rescoped-out 2026-12-12)
- **Tracks completed:** 0/2 (active; Track-3 KMP rescoped-out 2026-12-12)
- **Modules-under-watch:** 2/6 (sso.rs has two seam carves — roles.rs #4053, tests.rs dedup #4104 + callback dedup #4103 — counter stays 2/6 until sso.rs is fully split; four modules remain: sso / financial / lease / llm_document)
- **Quarantine burn-down:** registry.toml = 159 rows (pm-backend 157 / pm-security 2 / pm-devops 0) — **drift from sprint-status' 198**; reconciliation is a pm-devops top action this run

## Shipped since last run

- **#4118** code-review-ppt-web-ui-moderation-full-reload-nav-retry1 (client-side refetch)
- **#4117** code-review-api-core-rng-expect-panic (propagate CSPRNG failure)
- **#4115** refactor(api-server): extract spawn_background_worker into services/worker.rs
- **#4114** stalled-review-pr-3832 re-land: cargo-minor-patch 8 bumps + sentry 0.49.6
- **#4113** chore(deps): sqlx 0.9.0 → 0.9.1
- **#4112** test(reality-server): share fixtures in agency import pagination suite
- **#4111** refactor(api-server): centralize report-worker RLS cleanup
- **#4109** chore(frontend): npm-minor-patch dep group (partial)
- **#4108** code-review-reality-server-drainer-stub-silent-drop-retry1
- **#4107** code-review-api-core-fcm-legacy-api-decommissioned-retry1 (require FCM v1 OAuth)
- **#4106** test(UC-documents): guard DocumentSharePanel i18n regression
- **#4105** refactor(api-server): dedup report-schedule RBAC + update validation
- **#4104** refactor-reality-server-sso-tests-churn-2026-12-11 (dedup Path= extraction)
- **#4103** refactor(reality-server): dedup SSO callback PM-call error mapping
- **#4102** refactor(mobile): de.json locale parity
- **#4101** refactor(mobile): en.json locale ordering
- **#4100** docs(epic-sprint): shepherd mobile RN test-gap burn-down as parallel hardening axis
- **#4099** refactor(api-server): dedup documents core.rs handlers
- **#4098** fix(mobile): cs.json locale parity

## What's next (top 5, from pm-scrum-master)

1. [high] **Shepherd the second domain-seam carve on routes/sso.rs (SSO callback persistence or session eviction) now that roles.rs + tests.rs dedup are both landed** — owner: pm-scrum-master (dep: pm-backend)
2. [high] **Dispatch the dependabot pair #4116 (cargo-minor-patch) + #4110 (npm-minor-patch, remaining) through the 2-min auto-approve gate; keep one re-land plate per week on the burner** — owner: pm-scrum-master (dep: pm-devops)
3. [high] **Open a sprint-status reconciliation note recording the quarantine registry drift (cadence.md example still prints total=198 pm-devops=6 but registry.toml is at 159 rows, pm-devops=0, pm-security=2, pm-backend=157)** — owner: pm-scrum-master (dep: pm-devops)
4. [medium] **Mark the two mobile-native disposition action-list items done (track-3 rescope-out was formalized 2026-12-12 via decision note + PR #4100)** — owner: pm-scrum-master (dep: none)
5. [medium] **Watch open-PR aging — nothing older than 3 days in the dependabot pair; keep churn-driven refactor cadence (doc core.rs #4099, report-schedule RBAC #4105) steady** — owner: pm-scrum-master (dep: none)

## Blockers

- **Quarantine registry vs sprint-status drift (159 real rows vs 198 reported)** — cadence.md + sprint-status still print 2026-11-28 snapshot; pm-devops 6→0 + pm-backend 190→157 not reconciled; owner: pm-devops
- **Track-1 SSO decomposition momentum** — Two carves in without a dedicated sso.rs split PR; sso.rs itself unchanged; owner: pm-backend

## Role focus today

**pm-devops, pm-scrum-master**

- **pm-devops:** Reconcile the 159-vs-198 quarantine registry drift; dispatch the two open dependabot PRs (#4116 + #4110); cron the weekly cadence summary; file fresh cloud-runner KMP-egress issue per track-3 re-entry trigger.
- **pm-scrum-master:** Shepherd the next SSO seam carve; close out mobile-native disposition + re-evaluate-track-3 open actions (resolved by 2026-12-12 rescope-out); keep rebase cadence tight on dependabot re-lands.

## Coverage

49 stories, status breakdown preserved (all **done**). Scan kind: upkeep (2026-12-14). Epic rechecked this cycle: **epic-10a** (coverage_cursor advanced 0 → 1).

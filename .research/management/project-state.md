# Project State — 2026-12-22

<sub>Last regenerated: 2026-12-22T04:05:00Z by routine · role focus today: pm-frontend, pm-scrum-master</sub>

## Exec summary

Delivery scope (13 epics / 49 coverage stories) remains fully closed. Active sprint is the Hardening & Refactor track: modules-under-watch 2/6, release-248 quarantine burn-down 62/201 (139 open, due 2027-02-19). 20 PRs merged since 2026-12-20 — merging is working despite open issue #3215 saying it is wedged — but most were code-review fixes and moved neither sprint counter. Two of 3 open PRs have merge conflicts (#4144, #4245); the third (#4249) has changes requested. SSO decomposition still at 2/6: `pm_client.rs`+`mobile.rs` extracted, but `sso/mod.rs` is still 1025 lines (657 non-blank-non-comment) vs 250 LoC threshold.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done (coverage scope).
- **Modules-under-watch:** 2/6 (SSO decomposition incomplete; mod.rs still over threshold).
- **Quarantine burn-down:** 62/201 (139 open, all pm-backend; census re-run today; pace ≈2/day vs required ≈2.4/day).
- **Mobile-native (KMP):** rescoped-out (0/4, 4 parked items awaiting cloud-runner egress).

## Shipped since last run (2026-12-20 → 2026-12-22)

- 20 PRs merged on dev (#4230–#4251):
  - **Sprint-track:** #4235 keyset saved-search matcher w/ persisted watermark (resolves #4228); #4236 Track 2 counter reconcile + 5 stale rows deleted; #4243 reality screen-map drift sync
  - **Correctness / error-shape:** #4238 lease extraction fails closed (501); #4239 corrupt layout draft → 500 not 422; #4234 DocumentSearch timer leak
  - **Mobile correctness:** #4246 offline-queue enqueue serialized (silent data-loss fix); #4251 voice module tests
  - **UI / i18n / logging:** #4237 NotificationBell error branch; #4240 ErrorBoundary via DEV logger; #4242 WelcomeModal SVG i18n; #4244 LanguageSwitcher DEV logger; #4247 dispute evidence retry; #4250 announcements author line i18n; #4230 for-agents pricing guard; #4231 for-agents Server Component; #4232 realtor listing-edit i18n; #4233 price-map locale-aware; #4241 profile-pages i18n guard; #4248 saved-search price i18n

## What's next — top 5

1. **Burn down quarantine in batches** — move Postgres-dependent suites into the pg-integration lane; delete rows as they clear. Only item with a hard CI-failing date (2027-02-19). — owner: pm-backend
2. **Rebase #4245** (cascade-drop offline edits) against dev — keep the serialized enqueue from #4246 — and merge. — owner: pm-mobile
3. **Address changes-requested verdict on #4249** (surface offline queue write failures) + add screen test for rejected `queueForLater`. — owner: pm-mobile
4. **Rebase and undraft #4144** (portfolio-analytics pagination) — approve verdict since 12-16, now conflicting. — owner: pm-data
5. **Finish SSO decomposition** — bring `backend/servers/reality-server/src/routes/sso/mod.rs` under the 250 LoC threshold (currently 657 non-blank non-comment). — owner: pm-backend

## Blockers

- **Mobile-native (KMP) track** — parked (rescoped-out 2026-12-12). Operator-only infra unblock needed (`dl.google.com` egress or `ppt-bridge` MCP). owner: pm-devops
- **#4144, #4245** — merge conflicts with dev. owner: pm-data / pm-mobile
- **#4046** (approved PR #4016 worker-supervision contract test) — stalled on a non-mechanical conflict. owner: pm-qa

## Role focus today

- `pm-frontend` (rotating role): unstick #4245 / #4249 on the useOfflineSupport offline-queue thread; triage stale stacked UI PRs #3262 / #3272; re-check coverage.json screens still marked partial.
- `pm-scrum-master` (always-on): reconcile sprint-status.yaml vs code (SSO split, worker supervision); sprint synthesis; decide whether frontend/mobile hardening needs its own tracked workstream.

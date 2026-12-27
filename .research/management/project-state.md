# Project State — 2026-12-27

<sub>Last regenerated: 2026-12-27T04:11:00Z by routine · role focus today: pm-security, pm-scrum-master</sub>

## Exec summary

Delivery scope (13 epics / 49 coverage stories) remains fully closed. The Hardening & Refactor sprint continues at a steady cadence: **7 PRs merged** since the 2026-12-25 brief (no run landed on 2026-12-26 — routine lag 47h; under the 48h floor but notable). Theme of the batch is **RLS pool-safety** (#4285 + #4282) and **mobile-widget hardening** (#4277–#4280, native rollback + per-widget isolation + i18n-complete labels). Modules-under-watch counter unchanged at **3/6** (SSO/vote/reports done; financial / lease_abstraction / llm_document remain — #4283's `llm.rs` max-retries hardening is a fix inside `llm_document` watch area, but is not a decomposition). Quarantine burn-down counter unchanged at **62/201** (139 open; PR #4261 still open as the burn-down lever). PR surface: 2 open PRs (#4261 RLS-lane de-quarantine, #4215 saved-search keyset) + the usual dependabot queue.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down.
- **Epics:** 13/13 done (coverage scope).
- **Modules-under-watch:** **3/6** (sso + vote + reports done; financial / lease_abstraction / llm_document remain). #4283 hardened `llm.rs` max_retries honoring but left file size at ~770 LoC — doesn't move the Track-1 counter.
- **Quarantine burn-down:** 62/201 (139 open; counter unchanged; pace ≈1.7/day vs required ≈2.5/day → trajectory risk against 2027-02-19 deadline).
- **Mobile-native (KMP):** parked (0/4; follow-up issue #4263 still open, owner `pm-devops`, target `2027-Q1`).
- **Security signal today (role rotation):** pool-safety discipline from #3583/#3734 extended to api-core request extractors (#4285) + tenant-config SYSTEM-context handler (#4282) — closes an under-covered RLS-context-bleed surface. See *Security focus* below.

## Shipped since last run (2026-12-25 → 2026-12-27)

- 7 PRs merged on `dev` (#4277, #4278, #4279, #4280, #4282, #4283, #4285):
  - **Security — RLS pool-safety batch:** #4285 `code-review-api-core-rls-context-pool-leak` — api-core `RlsConnection`/`SimpleRlsConnection`/`HostRlsConnection` extractors now route through `tenant_context::clear_or_discard` on release, matching the pool primitives hardened in #3583/#3734. Closes the open backlog item of the same slug. #4282 `code-review-api-handlers-tenant-config-rls-context-bleed-retry1` — hardens the super-admin SYSTEM reads of `agency_branding` + `tenant_feature_flags` against context bleed on the unauthenticated `GET /tenant-config` host-resolved path. Both ship with regression tests (`rls_context_bleed_tests.rs`, `clear_or_discard` wiring).
  - **Mobile widgets hardening:** #4277 unregisters native widget state before deleting JS config (prevents orphan native updates on remove); #4278 isolates per-widget native refresh in `updateAllWidgets` (one failure no longer halts the whole batch); #4279 localizes widget quick-action + announcement labels across all 6 locales; #4280 unregisters native updates on `configureWidget` rollback. Collectively de-risk the WidgetBridge churn pattern that flagged on 2026-12-25.
  - **Integration retry hardening:** #4283 `pm-integration-audit-lease-abstraction-external-deps-2026-12-18-retry1` — `backend/crates/integrations/src/llm.rs` now honors `max_retries` on terminal errors (previously retried past the cap). Regression test in `llm_retry.rs`.

## What's next — top 5

1. **Burn down quarantine in batches** — #4261 (draft→ready 2026-12-23; 4 days in review, `updated_at` ticking 2026-12-27) is the first in-flight burn-down lever (`rls_smoke_tests` into the gated RLS lane). 2027-02-19 deadline remains the only hard CI-failing date. — owner: pm-backend
2. **Un-stall #4215** (saved-search keyset pagination) — open since 2026-12-19 (8 days), only COMMENTED reviews (author + copilot-bot), no `reviewDecision`. Stalled-review signal fires this run. Request a human review or merge if copilot approved. — owner: pm-scrum-master
3. **Start next Track-1 decomposition** — bring one of `financial.rs` / `lease_abstraction.rs` / `llm_document.rs` under 250 LoC (mirror the SSO carve). #4283 was a surface fix, not a decomposition. Track-1 counter 3/6 → target 4/6. — owner: pm-backend
4. **Audit RLS Drop-path clear coverage** — #4285 hardened the explicit `release()` path, but the `spawn_clear_context` Drop fallback (fires on panic / request abort) is still only covered by unit tests. Add an integration test that forces cancellation mid-release and asserts no RLS context leaks to the next pool checkout. — owner: pm-security
5. **Branch-guard infra bug (#4284)** — `branch-guard.sh` substring-matches `master` and blocks force-push of `pm-scrum-master-*` feature branches. Low-blast-radius fix (one anchor regex), but currently forcing operators to bypass the guard. — owner: pm-devops

## Blockers

- **Mobile-native (KMP) track** — parked (rescoped-out 2026-12-12; follow-up issue #4263 opened 2026-12-24 as Track-3 re-entry gate). Operator-only infra unblock needed. owner: pm-devops, target: 2027-Q1
- **#4144** — merge conflict with `dev`; approved 12-16; now surfaced as issue #4269 after quarantine SLA. owner: pm-data

## Role focus today

- **pm-security** (role rotation idx 5): the RLS pool-leak class is now covered end-to-end at the explicit release boundary — PR #4285 extends the clear-or-discard discipline from `db` crate primitives into the three api-core extractors, closing the gap identified in the `code-review-api-core-rls-context-pool-leak` finding. PR #4282 completes the same discipline on the unauthenticated `GET /tenant-config` super-admin SYSTEM-context path. **Residual risk:** the Drop-path fallback (`spawn_clear_context`) is still only exercised by unit tests — a racy request-cancel between `release()` and Drop could theoretically leak elevated context on the pool. Added as action-list item (priority medium). Also opened risk R-pm-security-rls-pool-exhaust-2026-12-27 — the clear-or-discard discipline hard-closes any connection whose clear fails, so a cascading transient Postgres hiccup under load could amplify into pool exhaustion; worth a discard-rate counter + alert.
- **pm-scrum-master** (always-on): 7 PRs merged on the rolling window — the mobile-widgets code-review slice (2026-12-24) converged in <72h via #4277/#4278/#4279/#4280; the api-core / api-handlers RLS slice converged in <48h via #4285/#4282. Stalled: PR #4215 at 8 days (author + bot reviews only). PR #4261 on day 4 of review — still within SLA. One potential false-rebuild signal to watch: the WidgetBridge.ts hotspot counter now sits at `runs_seen=1` (2026-12-25) → this run's churn (50 lines) did not land in the top-3, so it stays at 1 rather than becoming `repeated-churn`. Mobile-widgets code is stabilizing.

## Coverage upkeep

- `coverage.json` regenerated `generated=2026-12-27T04:10:16Z` (upkeep mode — no story structural changes).
- Rotating epic index: **9 → 10** (of 13 distinct epics). Epic re-checked this run: **epic-84** (S3 presigned URLs, E-signature email, price tracking, notification triggers, pgvector RAG) — all stories remain `status=done`; `last_checked` bumped to 2026-12-27. No merged PR this run matched an epic-84 keyword.
- scan_kind stays `upkeep`; authoritative rebuild requires `/ppt-project-management scan` on demand (not from the cloud routine).

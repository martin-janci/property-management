# Project State — 2026-12-24

<sub>Last regenerated: 2026-12-24T04:13:12Z by routine · role focus today: pm-qa, pm-scrum-master</sub>

## Exec summary

Delivery scope (13 epics / 49 coverage stories) remains fully closed. Active sprint is the Hardening & Refactor track: modules-under-watch advances from 2/6 → **3/6** (PR #4253 lands the reality-server `sso/mod.rs` decomposition, mod.rs now 94 non-blank lines, well under 250 LoC threshold). Release-248 quarantine counter unchanged at 62/201 (139 open, all pm-backend) — no row deletions this window. 7 PRs merged since 2026-12-22, dominated by code-review fixes (SSO account-enum IG3, mobile widget rollback, mobile top-level ErrorBoundary, portal webhook base-URL slash/whitespace guards) plus the re-land of #4245 cascade-drop as #4260 and a reality screen-map drift sync (#4256). Open PR surface: #4245 now re-landed; 2 drafts in flight (#4261 rls_smoke_tests de-quarantine, #4262 i18n refactor).

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done (coverage scope).
- **Modules-under-watch:** **3/6** (reports + vote + sso done; financial / lease / llm_document remain).
- **Quarantine burn-down:** 62/201 (139 open, all pm-backend; counter unchanged; pace ≈2/day vs required ≈2.4/day → trajectory risk against 2027-02-19 deadline).
- **Mobile-native (KMP):** rescoped-out (0/4, 4 parked items awaiting cloud-runner egress; new tracked issue #4263 names owner `pm-devops` and target `2027-Q1`).

## Shipped since last run (2026-12-22 → 2026-12-24)

- 7 PRs merged on dev (#4252–#4260):
  - **Modules-under-watch (SSO):** #4253 decompose `reality-server sso/mod.rs` into web/session_mgmt/exchange submodules (Track-1 2/6 → 3/6)
  - **Security / IG3 guard:** #4252 reality-server login IG3 regression guard for SSO-only account-enumeration
  - **Mobile correctness:** #4257 WidgetBridge configureWidget orphan-config rollback; #4258 mobile top-level ErrorBoundary; #4260 re-land #4245 cascade-drop offline edits (rebased, keeps #4246 serialized enqueue)
  - **Backend guard / edges:** #4259 portal webhook base-URL slash-only & whitespace edge-case regression tests (closes test-gap for PR #3900)
  - **Docs / screen-map:** #4256 reality `for-agents` screen-map drift sync for PR #4230

## What's next — top 5

1. **Burn down quarantine in batches** — move Postgres-dependent suites into the pg-integration lane; #4261 draft is the first in-flight burn-down lever (`rls_smoke_tests`). Only item with a hard CI-failing date (2027-02-19). — owner: pm-backend
2. **Start next Track-1 decomposition** — bring one of `financial.rs` / `lease_abstraction.rs` / `llm_document.rs` under 250 LoC threshold (mirror the SSO carve pattern; Track-1 counter 3/6 → 4/6). — owner: pm-backend
3. **Un-draft #4261 + #4262** — de-quarantine rls_smoke_tests (#4261, high) and i18n sync-key helper refactor (#4262, medium); keep drafts moving to avoid #3987/#4000-style stalls. — owner: pm-frontend / pm-qa
4. **Rebase stalled #4144** (portfolio-analytics pagination, approved since 12-16, now merge-conflicted). — owner: pm-data
5. **Close the 4 screen-map-drift items** — #4231/#4232/#4233/#4248 (reality) in one batch PR; drift backlog is not shrinking on net. — owner: pm-qa

## Blockers

- **Mobile-native (KMP) track** — parked (rescoped-out 2026-12-12; follow-up issue #4263 opened 2026-12-24 as Track-3 re-entry gate). Operator-only infra unblock needed (`dl.google.com` egress or `ppt-bridge` MCP). owner: pm-devops, target: 2027-Q1
- **#4144** — merge conflict with dev; approved 12-16. owner: pm-data

## Role focus today

- `pm-qa` (rotating role): verify regression-test coverage of the 7 merged PRs (all 7 shipped with tests); drive the 4 open screen-map-drift items to zero in a batch; progress `test-gap-pr-3900-no-regression-test-retry2` before 2/2 failure; keep #4261 moving.
- `pm-scrum-master` (always-on): Track-1 counter advanced to 3/6 with SSO decomp done; pick next watch module (financial / lease / llm_document) and open a per-module seam-triage note; monitor draft PR surge (#4261, #4262) against the 48h promote-or-close rule.

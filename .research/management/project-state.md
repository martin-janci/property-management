# Project State — 2026-12-23

<sub>Last regenerated: 2026-12-23T04:05:00Z by routine · role focus today: pm-qa, pm-scrum-master</sub>

## Exec summary

Delivery scope (13 epics / 49 coverage stories) remains fully closed. Active sprint is the Hardening & Refactor track: modules-under-watch 2/6 → **3/6 pending DoD sign-off** after #4253 brought `routes/sso/mod.rs` from 1025 → 216 lines (under the 250 LoC threshold in one pass); release-248 quarantine burn-down unchanged at 62/201 (139 open, due 2027-02-19). 3 PRs merged since 2026-12-22 (#4252 IG3 regression test for SSO-only login account-enumeration, #4253 SSO decomposition, #4256 docs-only screen-map sync). The main QA block this cycle is stalled mobile PR #4245 (approved + CI green, `mergeable_state=dirty`; dispatcher stopped retrying after 3 non-mechanical conflicts) tracked by open issue #4254 (`needs-human-review`).

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done (coverage scope).
- **Modules-under-watch:** **2/6 → 3/6 pending DoD sign-off** (SSO `mod.rs` now 216 lines via #4253; tech-lead to confirm before the sprint-status.yaml counter advances).
- **Quarantine burn-down:** 62/201 (139 open, all pm-backend; 58 days to 2027-02-19; ≈16.8 rows/week required to stay on pace).
- **Mobile-native (KMP):** rescoped-out (0/4, 4 parked items awaiting cloud-runner egress).

## Shipped since last run (2026-12-22 → 2026-12-23)

- 3 PRs merged on dev (#4252–#4256):
  - **Security test-gap:** #4252 IG3 regression guard for SSO-only login account-enumeration (`classify_login` helper extracted; `login_account_enumeration_tests` module). Behaviour fix itself landed earlier in #4133 — this PR closes the IG3 gap at the helper level.
  - **Refactor (sprint-track):** #4253 `routes/sso/mod.rs` decomposed into `web/session_mgmt/exchange` submodules; mod.rs 1025 → 216 lines (657 → 94 non-blank non-comment); test suite unchanged.
  - **Docs:** #4256 `docs/screens/reality/for-agents.md` synced to PR #4230 (closes `screen-map-drift-pr-4230-reality`).

## What's next — top 5

1. **pm-frontend — rebase PR #4245** (`code-review-mobile-offline-4xx-drop`) onto dev — keep #4246 serialized enqueue + #4249 write-failure surfacing + both sides' `it()` cases; close #4254 on merge. [high]
2. **pm-backend — de-quarantine next batch** of needs-postgres tests into `backend.yml` pg-integration lane; target ≥17 rows/week to stay on 2027-02-19 pace. [high]
3. **pm-scrum-master — mark `watch-reality-server-routes-sso` done** in `sprint-status.yaml` and set modules-under-watch `items_completed: 3`, citing #4253. [medium]
4. **pm-backend — plan the next watch-module split** (candidates: `financial.rs`, `lease.rs`, `llm_document.rs`) — one module per PR, behaviour unchanged. [medium]
5. **pm-qa — add a Postgres-backed HTTP-level login test** comparing SSO-only / wrong-password / unknown-email responses so a handler-level enumeration oracle regression is caught. [medium]

## Blockers

- **PR #4245 / issue #4254 (`code-review-mobile-offline-4xx-drop`)** — approved, CI green, `mergeable_state=dirty`; dispatcher has stopped rebasing after 3 non-mechanical conflicts. owner: pm-frontend.
- **Mobile-native (KMP) Track 3** — parked (rescoped-out 2026-12-12). Operator-only infra unblock needed (`dl.google.com` egress or `ppt-bridge` MCP). owner: pm-devops.

## Role focus today

- `pm-qa` (rotating role): drive the #4245 rebase + re-review; add the SSO HTTP-level enumeration test; reconcile the 4 reality screen-map drift rows (#4231/#4232/#4233/#4248); tighten drift detection to skip test-only changes.
- `pm-scrum-master` (always-on): confirm SSO DoD and move modules-under-watch counter; plan the next watch-module split; keep a weekly quarantine quota on the burner.

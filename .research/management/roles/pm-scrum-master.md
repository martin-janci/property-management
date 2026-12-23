# pm-scrum-master — 2026-12-23

## Summary

The reality-server SSO split (#4253) and the login account-enumeration regression guard (#4252) landed since yesterday, but `sprint-status.yaml` still shows modules-under-watch at 2/6; the DoD confirmation is a tech-lead decision. The main risks this cycle are the stalled mobile offline PR #4245 and the quarantine burn-down (139 open, 58 days left, ≈17 rows/week needed).

## Exec summary

3 PRs merged since the 2026-12-22 brief (window: 2026-12-22T04:17Z → 2026-12-23T04:05Z). `routes/sso/mod.rs` dropped 1025 → 216 lines in #4253 — comfortably under the 250 LoC threshold, which advances modules-under-watch from 2/6 to 3/6 once a tech-lead signs off. #4252 closes the IG3 gap for the login account-enumeration finding whose behaviour fix had already shipped in #4133. #4256 is a docs-only screen-map sync for PR #4230.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done (coverage scope).
- **Tracks:** modules-under-watch 2/6 → 3/6 pending DoD sign-off; quarantine burn-down unchanged (139 open, all pm-backend, 58 days to 2027-02-19); mobile-native (KMP) rescoped-out, 0/4.

## Shipped since last run

- **#4252** `code-review-reality-server-login-sso-account-enum` — IG3 regression test for SSO-only login account-enumeration; `UserHandler::classify_login` extracted so the invariant is unit-testable without a live Postgres.
- **#4253** `refactor(reality-server): decompose sso/mod.rs into web/session_mgmt/exchange submodules` — pure refactor; mod.rs 1025→216 lines; public surface + test suite preserved via `pub use` re-exports.
- **#4256** `docs(screens): sync reality for-agents screen-map to PR #4230` — docs-only drift sync; closes `screen-map-drift-pr-4230-reality`.

## What's next (top 3)

1. **pm-frontend — rebase PR #4245 onto dev** keeping #4246's serialized enqueue and #4249's write-failure surfacing, and keeping both sides' it() cases. Blocked by human assignment — the dispatcher has stopped retrying after 3 non-mechanical conflicts. [high]
2. **pm-backend — de-quarantine the next batch of needs-postgres tests** into the backend.yml pg-integration lane (≥17 rows this week to stay on pace for 2027-02-19). [high]
3. **pm-scrum-master — mark `watch-reality-server-routes-sso` done** in `_bmad-output/implementation-artifacts/sprint-status.yaml` and set modules-under-watch `items_completed: 3`, citing #4253. [medium]

## Blockers

- **PR #4245 / issue #4254 (`code-review-mobile-offline-4xx-drop`)** — approved, CI green, but mergeable_state=dirty after 3 auto-rebase attempts; non-mechanical add/add conflict in `frontend/apps/mobile/src/hooks/useOfflineSupport.ts(.test.ts)`. owner: pm-frontend.
- **Track 3 (mobile-native KMP)** — Gradle cannot reach `dl.google.com` from the cloud runner (#2652); 2 `ready` backlog items are structurally unclaimable. owner: pm-devops.

## Risks

- Quarantine registry misses the 2027-02-19 deadline (139 rows, 16.8/week pace needed) — prob medium, impact high.
- Resolving the #4245 conflict silently drops a test case or reverts the #4246 serialized enqueue — prob medium, impact high.
- #4245 drifts further; #4249 already touches the same test file — prob medium, impact medium.
- SSO split moved bulk into sibling files (`web.rs` 454, `tests.rs` 1837) — prob low, impact low; watch churn.

## Decisions needed

- Confirm SSO decomposition meets DoD (mod.rs 216 lines) and move the counter to 3/6 — owner: pm-tech-lead.
- Relabel the 2 `ready` KMP backlog items as `parked`/`gated` since Track 3 is rescoped out — owner: pm-scrum-master.

## Role focus today

- pm-qa (rotation slot 3; next: pm-devops @ idx 4).

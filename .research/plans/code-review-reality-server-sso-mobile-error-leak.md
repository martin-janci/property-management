# code-review-reality-server-sso-mobile-error-leak

**Vector:** security
**Score:** 3
**Source:** Phase 1.5 rotating expert review 2026-12-14 (reality-server segment, churn-aligned on `routes/sso/tests.rs`)
**Confidence:** high

## Hypothesis
PR #4103 landed `sso_callback_sanitized_error` (log-then-generic) and `sso_callback_pm_call_error` (503-vs-400 classifier) in `routes/sso/mod.rs:403-482`, and its own module-level doc (lines 416-425) declares these helpers are "used by every SSO JSON handler that persists via a DB-backed service — the OAuth callback as well as the mobile token exchange / validation and session-sync handlers". In practice the migration only landed on the OAuth callback path; `create_mobile_sso_token`, `validate_mobile_sso_token`, `exchange_pm_token`, and `sync_session` still interpolate `e.to_string()` into `SsoError::new(code, …)` and still return 401 for PM transport failures. The leak echoes verbatim PM 5xx response bodies (from `introspect_pm_token` at mod.rs:1141-1146 and `get_user_info` at mod.rs:1064-1069) plus raw sqlx/anyhow strings back to unauthenticated callers, and the 401 classification tells the mobile client/browser to not retry on a transient PM outage.

## Evidence
- `backend/servers/reality-server/src/routes/sso/mod.rs:745,762,774` — `create_mobile_sso_token`: three `SsoError::new(…, &e.to_string())` branches echo introspect / userinfo / sqlx errors
- `backend/servers/reality-server/src/routes/sso/mod.rs:826` — `validate_mobile_sso_token`: `validate_and_consume_token` sqlx error echoed via `e.to_string()`
- `backend/servers/reality-server/src/routes/sso/mod.rs:1221,1239,1387,1422` — `exchange_pm_token` + `sync_session` repeat the same pattern across introspect + userinfo + persistence
- `backend/servers/reality-server/src/routes/sso/mod.rs:386-425,463-482` — helpers that should be used (`sso_callback_sanitized_error`, `sso_callback_internal_error`, `sso_callback_pm_call_error`); the doc comment itself states which handlers must call them
- `backend/servers/reality-server/src/routes/sso/mod.rs:1143-1145,1066` — the raw PM response body IS interpolated into the `anyhow!` chain at these points, so any `.to_string()` leaks it

## Files
- `backend/servers/reality-server/src/routes/sso/mod.rs:745`
- `backend/servers/reality-server/src/routes/sso/tests.rs`

## Dependencies

## Required capabilities
- [x] C1 — Systematic debugging
- [ ] C2 — Seed data
- [ ] C3 — Dev instance running
- [ ] C4 — Browser
- [ ] C5 — ADB device
- [x] C6 — Verification before completion
- [ ] C7 — Code-review reception

**Execution mode (auto-derived from the ticks):**
Mode: cloud-ok

## Repro steps
1. `cargo test -p reality-server --test sso_mobile_token_tests test_create_mobile_sso_token_pm_introspect_body_sanitized` on `dev` HEAD — the test asserts the 401 response body does NOT contain sqlx/anyhow text or the PM response body excerpt. Expected: test FAILS today because `SsoError::new("invalid_token", &e.to_string())` at mod.rs:745 echoes the full `anyhow!("Token introspection failed ({status}): {error_text}")` payload.
2. Expected after fix: test passes, body is the generic `"Invalid or expired token"` string the callback uses, upstream error logged server-side only.

## Suggested approach
1. Grep `backend/servers/reality-server/src/routes/sso/mod.rs` for `SsoError::new\((?:[^)]*),\s*&?e\.to_string\(\)` (or the `&format!` equivalent) — expect ≥8 offenders in `create_mobile_sso_token`, `validate_mobile_sso_token`, `exchange_pm_token`, `sync_session`.
2. For each offender that originates from `introspect_pm_token(…).map_err(…)` or `get_user_info(…).map_err(…)` call sites, swap the `map_err` closure body for `sso_callback_pm_call_error(e, "invalid_token", "Invalid or expired token")` (or the matching `userinfo` fallback pair). Mirror the callback's choices at mod.rs:570-593.
3. For each offender that originates from a DB-backed service call (`sso_token_service.create_mobile_token`, `validate_and_consume_token`, user upsert, session persistence), swap to `sso_callback_internal_error("token_create_failed", "Could not create SSO token at this time", &e)` (status is baked in — 500).
4. Remove the now-unused `&e.to_string()` interpolations; `tracing::error!(error = %e, …)` inside the helpers covers server-side diagnosis.
5. Add a regression suite in `routes/sso/tests.rs` (sibling of the churning tests module): one test per handler × failure-class combination asserting (a) status code matches the callback policy and (b) the response body is the fixed static string, not a leak.
6. Update the module doc at mod.rs:416-425 only if the policy changes; the current doc is already accurate — this PR makes it true.

## Alternatives considered
- **Extend only the security leak, leave the 401→503 classification for a separate PR** — rejected because both concerns originate from the same `.map_err` closures at the same lines; fixing one without the other requires editing the same closure twice and leaves the regression PR #4103 already fixed on the callback half-done.
- **Introduce a mobile-specific helper (`sso_mobile_sanitized_error`) instead of reusing the callback helper** — rejected because the policy is identical (log-then-generic + 503-vs-non-503 split) and a second helper encourages drift; the existing helpers' names are callback-flavoured but the doc explicitly scopes them to all four handler families.

## Root-cause trace
1. Symptom: unauthenticated callers of `POST /sso/mobile/token`, `POST /sso/mobile/validate`, `POST /sso/exchange`, and `POST /sso/sync` receive verbatim upstream PM response bodies and raw sqlx error strings in the `error_description` field of `SsoError`; transient PM transport failures are reported as 401 "invalid_token" (non-retryable to mobile/browser) instead of 503 "identity_provider_unavailable" (retryable).
2. ← At `routes/sso/mod.rs:745`, `:762`, `:774`, `:826`, `:1221`, `:1239`, `:1387`, `:1422` each `.map_err(|e| (StatusCode::UNAUTHORIZED, Json(SsoError::new(code, &e.to_string()))))` interpolates the underlying error into the client body and hard-codes 401 regardless of whether `e` is a transport-outage `reqwest::Error`.
3. ← The upstream errors carry the leaky payload: `introspect_pm_token` constructs `anyhow!("Token introspection failed ({status}): {error_text}")` with verbatim PM body at mod.rs:1143-1145, and `get_user_info` does the same at mod.rs:1066. For persistence errors, sqlx surfaces table/column/constraint names and pool state via `Display`.
4. Origin: PR #4103 (`refactor-reality-server-sso-mod-churn-2026-12-11: dedup SSO callback PM-call error mapping`) introduced the helpers and the module doc asserting cross-handler scope, but changed only the callback. The mobile/exchange/sync handlers predate the helper by ~3 months (sso module split landed 2026-12-11 via PR #4000) and have carried the bare `e.to_string()` pattern since.

## Test plan
- [ ] `backend/servers/reality-server/tests/suites/sso_mobile_token_sanitized_error_tests.rs` (new) — assert `create_mobile_sso_token` response body does NOT match `database|pool|sqlx|Token introspection failed|anyhow` when PM introspect fails; assert status is 503 when `reqwest::Error::is_connect()` / `is_timeout()` holds, 400 otherwise
- [ ] Equivalent coverage for `validate_mobile_sso_token`, `exchange_pm_token`, `sync_session` in the same suite (or siblings) — one `#[tokio::test]` per handler × (pm-outage | pm-reject | db-error) matrix
- [ ] `cargo test -p reality-server sso_mobile_token_sanitized_error` locally before PR

## Out of scope
- Rotating secrets or audit-logging changes
- Renaming the helpers (current `sso_callback_*` names stay; the doc already explains the broader scope)
- Expanding to non-SSO reality-server routes (separate backlog row `code-review-reality-server-db-error-leak-to-client` already closed as a different scope)

## After-merge
- Move this file to `plans/_archive/code-review-reality-server-sso-mobile-error-leak.md`
- Mark the matching `backlog.json` row as `status: "done"`
- Mark the sibling `code-review-reality-server-sso-mobile-outage-401` row (bug, score 2) as `status: "done"` with evidence "resolved alongside security-leak fix: transport-failure 503 classification landed in the same PR"

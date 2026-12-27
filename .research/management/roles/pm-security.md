# pm-security — 2026-12-27

## Headline

The RLS clear-or-discard discipline from the `db` crate (PR #3583 / #3734) is now extended end-to-end to the api-core request extractors (#4285) and to the unauthenticated `GET /tenant-config` super-admin SYSTEM-context path (#4282). Both ship with regression tests. This closes the under-covered surface of the "RLS context bleed across pooled connections" class.

## This-run observations

- **#4285 — `code-review-api-core-rls-context-pool-leak`**: `RlsConnection`, `SimpleRlsConnection`, `HostRlsConnection` were previously calling `clear_request_context` directly and only logging on error — on failure the connection was still returned to the pool with elevated RLS context. The new release path routes through `tenant_context::clear_or_discard`, which detaches + hard-closes the connection on clear failure. Diff is `backend/crates/api-core/src/extractors/rls_connection.rs` only; one-file change, defensive. Confidence that the fix is correct: high (mirrors the previously-hardened `RlsGuard::release` / `RlsPool::acquire_public` / Drop paths).
- **#4282 — `tenant-config-rls-context-bleed-retry1`**: `GET /tenant-config` is unauthenticated and host-resolved. It reads `agency_branding` + `tenant_feature_flags` on a SYSTEM super-admin context (`is_super_admin=true`, bypasses RLS). The context *was* being set on acquisition, but the release path wasn't routing through `clear_or_discard`. #4282 adds that + a `rls_context_bleed_tests.rs` regression suite. Touches four production files (`tenant_config.rs`, `agency_branding.rs`, `tenant_feature_flag.rs`, tests) — scope is appropriate.

## Residual risks

1. **Drop-path clear coverage** (medium) — the `release()` method is the common path, but the Drop fallback (`spawn_clear_context`) fires on panic / request cancel. It's unit-tested but not integration-tested. A racy cancel between `release()` begin and Drop could in theory leak elevated context. Action: integration test.
2. **Pool exhaustion on cascading clear failure** (low prob × high impact) — the hardened discipline means a transient Postgres hiccup during request release discards every in-flight RlsConnection instead of returning it. #4285 widens the surface. Mitigation: dashboard counter on RlsConnection discards/sec with alert at 5× baseline for 5 min. Added as risk R-pm-security-rls-pool-exhaust-2026-12-27.
3. **The three extractors share a class name pattern (`*RlsConnection`)** — any future extractor added by a developer who doesn't know the `clear_or_discard` discipline will reintroduce the leak. Consider a `#[must_use]`-style clippy lint or a doc-comment in `rls_connection.rs` that explicitly points new authors to `clear_or_discard`.

## Next actions

- [medium] **Audit RLS Drop-path clear coverage** — add integration test forcing request cancellation mid-release; assert no RLS context leaks to the next pool checkout. Owner: pm-security. Dependency: none. Action-list id: `pm-security-audit-rls-drop-path-clear-coverage-2026-12-27`.
- [low] **Add pool-discard counter + alert** — dashboard + Prometheus/metrics exposure of `rls_connection_discarded_total`, alerting at `rate(...[5m]) > 5× baseline`. Owner: pm-devops (observability), pm-security (threshold tuning).

## Blockers

None this run.

## Decisions needed

None this run.

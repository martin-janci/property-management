# pm-integration — 2026-12-18

## Summary

Static review based on supplied Phase-1 context only. The integration boundary (api-server OAuth provider ↔ reality-server SSO consumer) was hardened this window (#4152, #4156, #4158, #4161, #4177), with no TypeSpec/OpenAPI change. Main residual risks are churn in `sso/mod.rs` and unverified failure-mode contracts.

## Next actions

- **[high]** Document the SSO failure-mode matrix (DB-out fail-safe, refresh cache invalidation, logout revoke) in `docs/api` and reality-server docs — dependency: none — DoD: Matrix lists status codes, retry safety and fail-open/closed behavior per scenario
- **[high]** Land or close draft #4179 (SSO extract) after sso/tests.rs coverage for #4156, #4158 and #4152 is confirmed — dependency: pm-qa — DoD: Merged or closed; sso/mod.rs churn stops; tests green
- **[medium]** Verify #4161 typed-400 unknown-FK policy is applied consistently across api-server and reality-server error mappings — dependency: pm-security — DoD: Grep audit finds no raw FK/DB error text in responses; contract tests exist
- **[medium]** Confirm `/logout` revoke failure semantics from #4177 (error surfaced vs best-effort) are in the OpenAPI responses — dependency: none — DoD: Spec lists the failure code, or the decision is recorded as intentional
- **[low]** Review `lease_abstraction.rs` churn (3 changes) for an unstable external dependency; check timeout, retry and idempotency — dependency: none — DoD: Timeouts, retries and error mapping are documented or ticketed

## Risks

- **Refresh and cache-invalidation race** — SSO token cache could serve stale/revoked tokens between api-server revoke and reality-server cache (medium × high). Mitigation: TTL cap + revoke-propagation test; confirm pub/sub invalidation path.
- **Fail-safe on DB-out (#4158)** could deny valid sessions during outage — user-visible availability regression (medium × medium). Mitigation: define intended behavior + metric & alert.
- **Hotspot `sso/mod.rs` + open #4179 extract** could cause merge conflicts and regress security fixes (medium × medium). Mitigation: sequence #4179 after fixes, rebase, test.
- **Error sanitizer policy drift** — other cross-server routes may still leak details as #4152 did (low × high). Mitigation: audit pass using #4161 policy.

## Open questions

1. Is the SSO token cache invalidation synchronous or event-driven (Redis pub/sub), and max staleness?
2. Does reality-server retry/time out when calling api-server for session sync, and are those calls idempotent?
3. What is the intended `/logout` response when token revoke fails after #4177?
4. What external dependency does `lease_abstraction.rs` call, and who owns its contract?
5. Does #4180 (ESIGN test isolation) touch any external e-sign provider contract?

## Decisions needed

- Fail-open vs fail-closed policy for SSO session sync when DB is down — owner: pm-architect
- Whether to freeze `sso/mod.rs` refactors until the security fixes settle — owner: pm-scrum

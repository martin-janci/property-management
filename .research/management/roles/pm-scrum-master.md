# pm-scrum-master — 2026-12-28

## Summary

Hardening-refactor sprint stayed in a steady state through 2026-12-27: 8 PRs merged — all code-review / churn hardening fixes landed by the dispatcher — but no counter moved on Track 1 (modules-under-watch, 2/6) or Track 2 (quarantine burn-down, 62/201). Phase 1.5 surfaces one new refactor finding (api-core dead authz middleware, ~900 LoC with zero route callers) that is a genuine candidate for a decomposition / delete decision.

## Shipped since last run

- #4286 cover RlsConnection Drop fallback (spawn_clear_context) — RLS Drop-path integration test coverage closing the #4285 gap
- #4288 surface swallowed mark-read-on-view DB error in reality-server — data-integrity fix on the read-side-effect path
- #4289 gate public agency detail reads on verified status — closed a visibility gap serving unverified/suspended agencies to the public API
- #4290 saturate host-resolution cache deadline — crash-path hardening on operator-configurable TTL
- #4291 TenantExtractor fails closed on role-lookup DB error — removed a Guest fail-open auth bypass
- #4292 pin LLM max_retries honoring boundaries — integration safety cap
- #4293 characterize RlsConnection release() pool-leak hardening (tests only)
- #4294 characterize workflow_executor retry + dispatch (tests only)

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch + release-248 Quarantine Burn-down
- Epics done: 2 / 6

## Next actions

- [medium] Decide the api-core dead authz middleware disposition (delete vs wire ≥1 real route behind require_admin / require_authenticated) — Phase 1.5 flagged ~900 LoC with zero callers  _(dep: pm-tech-lead, DoD: either authorization.rs + feature_guard.rs removed with their re-exports, or at least one production route registered via from_fn(require_*) + an integration test proving the extractor-order composes with host_tenant_middleware + TenantExtractor)_
- [high] Land the named SSO sso/pm_client.rs seam extraction (PKCE + exchange_code_for_tokens + get_user_info + introspect_pm_token helpers) — next decomposition owed on watch-reality-server-routes-sso  _(dep: pm-backend, DoD: mod.rs ≤250 LoC or another named seam plan; items_completed 2/6 → 3/6)_
- [high] Resume Track 2 quarantine burn-down cadence — track has not moved since 2026-12-20 (62/201, 139 pm-backend rows remain, deadline 2027-02-19 is 53 days away)  _(dep: pm-backend, DoD: ≥17 rows fix+deleted per week so the 2027-02-19 deadline is realistic; at least one batch delivered this week)_
- [medium] Reconcile stalled dependabot cluster (#3443 utoipa-swagger-ui 15d, #3449/#3448/#3446 expo-* 15d, #4165 github-script 10d) and dead backend-CI-unblock PRs (#4006/#4018/#4019/#4024/#4025/#4028/#4031)  _(dep: pm-devops, DoD: every PR >14 days old either merged, rebased + reviewed, or explicitly closed with a one-line reason)_
- [medium] Act on issue #4287 (stalled-pr follow-up for the closed PR #4215 saved-search keyset pagination) — the body documents a real tie-break defect but the fix landed via a different branch? Verify + close or reopen  _(dep: pm-tech-lead, DoD: either a landed PR carries the (published_at, id) tuple cursor + regression test and #4287 is closed, or the fix is re-promoted onto a new branch)_

## Risks

- **medium/high**: api-core authz + feature-gate framework (~900 LoC, security-sensitive) is declared public API via `middleware::mod.rs` re-exports but exercised only by its own tests — a future route wiring it will be the first to hit edge cases in extractor ordering and may introduce silent auth bypasses — mitigation: either decommission (delete the modules + their re-exports) or wire at least one route through it with integration coverage before any new consumer adopts it
- **medium/medium**: Track 2 (quarantine burn-down) has moved 0 rows in 8 days (62/201 since 2026-12-20); at the required 17/week cadence the 2027-02-19 deadline is already slipping — mitigation: pm-backend allocates ≥1 dispatcher slot per cycle to quarantine fix+delete; pm-scrum-master escalates if no counter movement by 2026-12-31

## Open questions

- Should the api-core authz / feature-gate modules be deleted outright or kept and wired — decision needs pm-tech-lead + pm-security sign-off
- Does #4215's closed-unmerged state mean the saved-search keyset fix landed via a different branch, or is #4287 asking us to re-promote the plan?

## Blockers

- **Track 3 (mobile-native backlog)** — rescoped-out 2026-12-12 pending operator cloud-runner KMP egress unblock; items parked, not dropped; re-entry gated on dl.google.com whitelist or ppt-bridge MCP wiring for dispatcher sessions (owner: pm-devops)

## Decisions needed

- Delete or wire the api-core authz + feature-gate middleware (feature_guard.rs + authorization.rs, ~900 LoC) — owner: pm-tech-lead
- Confirm whether #4215's intended fix landed via another branch (close #4287) or needs re-promotion (owner: pm-tech-lead)

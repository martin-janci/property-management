# pm-scrum-master — 2026-12-29

## Summary

Hardening-refactor sprint moved: 15 PRs merged (#4295 pm-data agency 404 contract, #4297–#4310 a dense dispatcher batch covering SSO seam, FCM eviction, residency fail-closed, 5 code-review landings, dead-authz deletion, marketplace + list-limit clamps, and the f64 money removal from report xlsx). Track 1 modules-under-watch ticks from 2/6 → 3/6 (api-core authz middleware deleted via #4299 + #4309, closing last cycle's "wire-or-delete" decision). Track 2 quarantine burn-down still unchanged at 62/201 (now 9 days without movement, deadline 2027-02-19 is 52 days away — slipping). Phase 1.5 surfaces a bug finding: the `money_cell` fix in #4302 narrowed to xlsx exports, leaving three AutomationEngine event-emit sites still round-tripping money through f64. One stalled-review signal fires on PR #4245 (7d idle, not dependabot — mobile-native cascade-drop fix).

## Shipped since last run

- #4295 pm-data assert by-slug suspended agency returns 404 (agencies 404 matrix)
- #4297 move PKCE helpers into sso/pm_client.rs seam (reality-server SSO decomposition)
- #4298 pm-data confirm reality-server mark-read-on-view: warn with inquiry_id + user_id (#4288 observability follow-up)
- #4299 delete dead api-core authz middleware (scrum-master decision from 2026-12-28)
- #4300 evict malformed FCM tokens
- #4301 api-core announcement roles legacy membership
- #4302 export financial reports with exact decimal money, not f64 (report xlsx scope)
- #4303 clamp unbounded list ?limit before SQL LIMIT
- #4304 surface unit-ledger DB errors
- #4305 enforce platform.signup_enabled in register handler
- #4306 propagate DB errors from report-export row-count estimate
- #4307 fail closed on data-residency audit chain check
- #4308 bump actions/github-script 7 → 9 (stalled-review-pr-4165 auto-fix landing)
- #4309 delete dead feature_guard middleware (code-review landing)
- #4310 clamp marketplace list limit at MAX_LIST_LIMIT

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch + release-248 Quarantine Burn-down
- Epics done: 3 / 6 (Track 1 ticks on api-core authz deletion)

## Next actions

- [high] Fold the AutomationEngine PAYMENT_RECEIVED / PAYMENT_OVERDUE event payloads onto exact-Decimal money — Phase 1.5 surfaced three live `.parse::<f64>().unwrap_or(0.0)` sites that #4302 did not reach _(dep: pm-backend, DoD: grep for the lossy round-trip returns 0 hits across financial.rs / automation_engine.rs / scheduler/mod.rs and a regression test covers at least one automation rule reading event.payment.amount)_
- [high] Resume Track 2 quarantine burn-down cadence — track has not moved since 2026-12-20 (62/201, 139 pm-backend rows remain, deadline 2027-02-19 is 52 days away) _(dep: pm-backend, DoD: ≥17 rows fix+deleted per week; at least one batch delivered this week)_
- [medium] Land the next sso/mod.rs decomposition seam — #4297 moved PKCE but the "mod.rs ≤250 LoC or named seam plan" target is still open on watch-reality-server-routes-sso _(dep: pm-backend, DoD: mod.rs ≤250 LoC or an explicit next-seam plan filed under docs/)_
- [medium] Ping PR #4245 (code-review-mobile-offline-4xx-drop) — 7d idle, author martin-janci, no reviewDecision; stalled-review signal fired this run _(dep: pm-tech-lead, DoD: reviewer feedback left or merged)_
- [medium] Reconcile stalled dependabot cluster (#3443 utoipa-swagger-ui, #3449/#3448/#3446 expo-*, #4162 tokio, #4164 gradle-wrapper, #4265 ktor, #4267 kotlin, #4268 npm-minor, #4276 cargo-minor) and the 7 dead backend-CI-unblock PRs (#4006/#4018/#4019/#4024/#4025/#4028/#4031) _(dep: pm-devops, DoD: every PR >14 days old either merged, rebased, or explicitly closed with a one-line reason)_

## Risks

- **high/medium**: AutomationEngine f64 money drift on live events — three `.parse::<f64>().unwrap_or(0.0)` call sites remain in payment-event emits after #4302; automation rules thresholding on amount will mis-fire and parse failures land as `0.0` — mitigation: next-action[high] above
- **medium/medium**: Track 2 (quarantine burn-down) has moved 0 rows in 9 days (62/201); at 17/week cadence the 2027-02-19 deadline is slipping — mitigation: pm-backend allocates ≥1 dispatcher slot per cycle; pm-scrum-master escalates if no counter movement by 2026-12-31

## Open questions

- Is the AutomationEngine event schema versioned anywhere, and would switching `payment.amount` from an f64 to a decimal string break existing rules?
- Does the portal-webhook outbound payload also carry money through the same f64 round-trip pattern?

## Blockers

- **Track 3 (mobile-native backlog)** — rescoped-out 2026-12-12 pending operator cloud-runner KMP egress unblock; items parked, not dropped; re-entry gated on dl.google.com whitelist or ppt-bridge MCP wiring for dispatcher sessions (owner: pm-devops)

## Decisions needed

- Confirm AutomationEngine event-payload amount representation (string vs number) — owner: pm-backend + pm-integration
- Whether to escalate Track 2 quarantine burn-down slippage now or wait one more week — owner: pm-scrum-master

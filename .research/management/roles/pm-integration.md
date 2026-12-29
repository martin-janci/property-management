# pm-integration — 2026-12-29

## Summary

Second rotation visit after 2026-12-18. The integration boundary (api-server ↔ reality-server SSO, automation-engine outbound emits, stripe + portal webhooks, and the FCM push surface) saw four landings in this window: the PKCE helper seam move into `sso/pm_client.rs` (#4297), FCM malformed-token eviction (#4300), data-residency audit-chain fail-closed (#4307), and the financial `money_cell` fix removing f64 round-trip from report exports (#4302). The SSO seam decomposition continues as previously recommended; the FCM finding closes a silent-token-churn hole on the push boundary; residency compliance now fails closed on audit-chain integrity. Residual integration risk centers on a Phase-1.5 finding this run: the `money_cell` fix removed the `.to_string().parse::<f64>().unwrap_or(0.0)` dance from report exports but **left three live automation-engine event-emit sites** still round-tripping money through f64 (financial.rs:1385 PAYMENT_RECEIVED, scheduler/mod.rs:1277 PAYMENT_OVERDUE, automation_engine.rs:1519 total amount). Automation rules keyed on `event.payment.amount` therefore still see lossy Decimal values with a silent `0.00` fallback — the same failure mode #4302's regression guard (`money_cell_preserves_exact_decimal_at_two_dp`) was written against.

## Shipped since last pm-integration run (2026-12-18)

- #4297 SSO PKCE helpers moved into `sso/pm_client.rs` seam (advances watch-reality-server-routes-sso decomposition)
- #4300 FCM malformed tokens evicted instead of silently churning on every push
- #4301 api-core announcement roles legacy-membership handling (role boundary)
- #4302 financial report xlsx exports emit exact 2-dp Decimal strings instead of f64 round-trip
- #4303 clamp unbounded list `?limit` before SQL LIMIT (defense-in-depth on list pagination contract)
- #4304 surface unit-ledger DB errors instead of returning 200 with empty transactions
- #4305 enforce `platform.signup_enabled` toggle in register handler (platform-flag contract)
- #4306 propagate DB errors from report-export row-count estimate
- #4307 data-residency audit-chain fail-closed (compliance contract hardening)
- #4309 delete dead api-core authz + feature_guard middleware (resolves last pm-integration cycle's "wire or delete" decision)
- #4310 clamp marketplace list limit at MAX_LIST_LIMIT (completes the list-limit audit)

## Next actions

- **[high]** Fold the automation-engine PAYMENT_RECEIVED / PAYMENT_OVERDUE event payloads onto exact-Decimal money (reuse `money_cell` or a dedicated `event_amount_string` helper) — dependency: pm-backend — DoD: `grep -rn "to_string().parse::<f64>().unwrap_or(0.0)" backend/servers/api-server/src/{routes/financial.rs,services/automation_engine.rs,services/scheduler/mod.rs}` returns 0 hits and a regression test covers at least one automation rule reading `event.payment.amount`
- **[medium]** Document the AutomationEngine event-payload contract (field names, types, precision guarantees, consumer rules) in `docs/api/automation-events.md` — dependency: none — DoD: file lists each event with field schema; replaces the current implicit contract that only lives in rule authors' heads
- **[medium]** Verify no other outbound JSON emit path still carries `.parse::<f64>()` on a Decimal (webhook payloads, portal callbacks, integration outbox) — dependency: pm-backend — DoD: audit-grep across `backend/servers/api-server/src/` confirms the three known sites are the only ones
- **[low]** Close the loop on #4307 data-residency audit-chain: add an integration test exercising the fail-closed path so a regression in the chain-check call surface fires before merge — dependency: pm-qa — DoD: `cargo test -p api-server data_residency::audit_chain_fail_closed` exists and asserts 503 (or whichever closed-status the fix uses)

## Risks

- **AutomationEngine f64 money drift on live events** (high × medium) — PR #4302 narrowed the money-precision fix to xlsx exports; the three remaining `.parse::<f64>().unwrap_or(0.0)` call sites in the emit paths silently round-trip payments and invoice totals through f64, and parse failures land as `"amount": 0.0` in the event payload. Automation rules that threshold on amount will mis-fire; a DoS or billing-dispute scenario is plausible if a rule routes refunds / write-offs on an amount comparison. Mitigation: next action [high] above.
- **SSO seam extraction backlog unresolved after #4297** (medium × medium) — the PKCE helpers moved into `pm_client.rs` but `sso/mod.rs` churn hasn't fully stopped; the "mod.rs ≤250 LoC or another named seam plan" target from the last pm-integration pass is still open. Mitigation: pm-backend sequences the next seam move before new SSO work.
- **Coverage.json is 100% done (49/49)** — the integration-boundary stories (SSO, portals, inbound webhooks, automation events, FCM push, data-residency) are all marked `status: done`. The map does not reflect this run's finding that one story's contract (automation-event money precision) is actually leaky. Mitigation: an upkeep pass should reopen the relevant story or fold the finding into a regression tracker, rather than letting the "all-done" dashboard mask new drift.

## Open questions

1. Is the AutomationEngine event schema versioned anywhere? If so, where — and does changing `payment.amount` from an f64 to a decimal-string break existing rules?
2. Should automation-event numeric fields be strings (preserving Decimal) or arbitrary-precision numbers (JSON Number)? Rules engine comparator semantics drive the choice.
3. Does the portal-webhook outbound payload also carry money, and does it use the same round-trip pattern?

## Decisions needed

- Confirm the AutomationEngine event-payload amount representation (string vs number) — owner: pm-backend + pm-integration
- Whether to reopen coverage story(ies) that depend on exact-money in event payloads given this leak — owner: pm-scrum-master

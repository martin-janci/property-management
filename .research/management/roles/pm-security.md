# pm-security — 2026-12-15

> Rotating run. Last run 2026-12-06 (9 days ago).

## Summary

A heavy SSO security cycle: PR #4124 carved pending-session storage into sso/sessions.rs (bounded eviction surface), #4125 sanitized mobile/exchange/sync PM-call errors, #4132 added a per-user-namespace regression against the dispute-draft crossuser-leak. The two pm-security-owned RLS quarantine rows stay parked at 66 days to the 2027-02-19 deadline. Primary security spotlight this cycle is the new sso/sessions.rs (280 LoC) — bounds, eviction, and tenant-scoping must land tests before the module graduates from Track-1 watch.

## Next actions

- **[high]** Security sweep of the new sso/sessions.rs (PR #4124, 280 LoC) — audit pending-session store upper bound per IP/tenant, pending-session TTL vs cleanup cadence, and that eviction cannot drop a legitimate session held by a concurrent exchange call — dep: pm-backend — DoD: A single pr-follow-up or regression test asserts: (a) per-tenant bound + rejection on overflow, (b) TTL eviction evicts only expired rows, (c) concurrent exchange + eviction does NOT drop the exchange's row (serialisation guarantee).
- **[high]** Harden the dispute-draft crossuser-leak regression (PR #4132 added FileDisputePageRoute.crossuser-draft.test.tsx 113 LoC on ppt-web side) with a reality-server-side counterpart — the same crossuser surface may exist on the public inquiry/listing-draft endpoint — dep: pm-backend — DoD: A reality-server integration test covers 'draft owned by user-A is not readable/editable by user-B in the same org' for every draft endpoint; the ppt-web test and the reality-server test cite each other in a shared fixture doc.
- **[medium]** Sweep all PM-call error paths outside SSO for the typed-400/sanitize pattern (#4125 sso/mobile/exchange/sync + #4127 record_trend FK) — financial.rs, lease.rs, llm_document.rs are the next watch-module hotspots — dep: pm-backend — DoD: A single policy note at docs/api/error-sanitize-policy.md lists the four sanitize contracts (typed 400, no raw DB error body, no stack trace, no SQLSTATE leak); any route touching an external PM call gets a lint/rustdoc marker.
- **[medium]** Plan the 2 pm-security-owned RLS/penetration quarantine rows (unchanged since the 2026-12-06 role run) for a dedicated FIX+DELETE PR well ahead of the 2027-02-19 (66 days) deadline — prefer a smaller boundary assertion over bumping `due` — dep: pm-qa — DoD: Both rows deleted from .github/quarantine/registry.toml (or rewritten as a smaller boundary assertion); the pm-qa weekly slice plan W2 (2026-12-19 → 2026-12-26) holds the PR window.
- **[low]** Promote the record_trend typed-400 (#4127) into a cross-server policy — any 'unknown FK' from a validated input must become a typed 400, not a 500 or raw body — dep: pm-tech-lead — DoD: A short decision note + one error-sanitize-helper landed in api-core; next backend-touching PR cites it.

## Risks

- **[medium/high]** sso/sessions.rs (new 280 LoC from #4124) may not enforce a per-tenant bound on the pending-session store — an unauthenticated flood can exhaust the store surface and deny legitimate SSO exchanges — mitigation: Add a unit + property test asserting a fixed bound + deterministic eviction (LRU-by-TTL preferred); fail CI on overflow-without-reject.
- **[medium/high]** Crossuser-draft leak pattern (fixed on dispute drafts by #4132) may also exist on other draft entities (vote draft, lease draft, announcement draft, inquiry draft) — the dispute-draft fix narrowed one surface but did not audit the rest — mitigation: Spawn a per-entity audit action in the next cycle; share the per-user-namespace key as a repository helper so every draft table uses the same key shape.
- **[medium/medium]** PM-call error sanitization is now partial — SSO + mobile + exchange + sync handlers covered (#4125) and record_trend covered (#4127), but financial/lease/llm_document routes still potentially leak raw DB errors — mitigation: One dedicated audit action (action 3 above) + an error-sanitize policy doc the dispatcher backlog can enumerate from.
- **[high/medium]** 2 pm-security quarantine rows stay stale (RLS + penetration coverage) — 66 days to 2027-02-19 deadline; the pm-qa W1 slice plan started this week but the pm-security rows are NOT in W1's scope — mitigation: Coordinate W2 slice plan slot for the 2 pm-security rows; FIX+DELETE policy means a revived test (even narrower) beats a `due` bump.

## Open questions

- Does sso/sessions.rs (#4124) enforce an upper bound on pending-session count, or is the bound only time-based (TTL)?
- Is the per-user-namespace key in #4132 (dispute draft) a shared helper the other draft tables already import, or copy-pasted inline?
- Which of the 2 pm-security RLS quarantine rows is cheapest to revive as a smaller boundary assertion — the RLS one or the penetration one?
- Does the record_trend typed-400 (#4127) wrap every FK column, or only metric_name?

## Decisions needed

- Approve 'unknown-FK → typed 400' as a cross-server sanitization policy (write to docs/api/error-sanitize-policy.md) — owner: pm-tech-lead
- Slot the 2 pm-security RLS quarantine rows into the pm-qa W2 slice (2026-12-19 → 2026-12-26) OR formally bump `due` with pm-security sign-off — owner: pm-scrum-master

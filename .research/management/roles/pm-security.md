# pm-security — 2026-12-26

<sub>Last run: 2026-12-26 by routine · prior run: 2026-12-15</sub>

## Summary

Static review found no security regression in the widget changes (#4277–#4279) and no proven cross-tenant leak, but the integrations portal-connection API is a stub that reports false success. No release blocker if that surface is unmounted or unused; otherwise it is must-fix before prod.

## Next actions

1. [high] Unmount or return 501 from the portal connection and inquiry routes in `backend/servers/api-server/src/routes/integrations/install.rs`. `create` returns 201 with a webhook URL without persisting anything, `delete` returns 204 for any id, and both list routes return `[]`. `get`, `delete`, `mark-read` and `archive` have no authorization check, so any real implementation must add org scoping and a cross-org 403/404 test. DoD: no false 201/204 responses; routes either unmounted/501, or persisted with RLS and two-org negative tests on every by-id and list handler. Must-fix before prod if the feature is exposed. (dep: pm-backend)
2. [high] Retire or harden `POST /api/v1/integrations/webhooks/portal/{connection_id}` (`webhook/portal.rs`). It verifies HMAC and timestamp with one global `PORTAL_WEBHOOK_SECRET`, never checks `connection_id`, discards the event and returns 200. DoD: route removed in favour of the persisting `routes/portal_webhooks.rs` surface, or it uses a per-connection secret, returns 404 for unknown ids and persists before returning 200. (dep: pm-backend)
3. [medium] Clear native widget data and registrations on logout and org switch before any `PPTWidget` native module ships. `resetLocalData` removes the JS widget configs and cache but does not call native unregister or clear. DoD: session change tears down every native widget before the configs are purged; test asserts it; in-flight `updateAllWidgets` cannot repopulate the prior tenant's data. (dep: pm-mobile)
4. [medium] De-quarantine the 9 `rls_penetration_tests.rs` rows (due 2027-02-19, 55 days away) into the gated RLS CI lane. Open PR #4261 covers `rls_smoke_tests` by its title, not this file. DoD: all 9 tests run in CI against Postgres under a non-bypass role and their registry rows are deleted. (dep: pm-qa)
5. [medium] Security-review open PR #4245 (offline edits cascade-dropped after a 4xx-rejected parent CREATE) for sync integrity. DoD: tests show that 401/403 after a tenant switch, 408 and 429 do not permanently drop queued edits; dropped edits are shown to the user; queue cannot replay under another user. (dep: pm-mobile)

## Risks

- An org admin believes a portal connection was created or revoked when nothing happened; the portal then posts to a URL that acknowledges with 200 and drops the event, losing leads. (medium / medium — mitigation: return 501 or unmount until persistence exists)
- A future implementation of the portal by-id handlers keeps the current ignored-auth signature and introduces cross-org IDOR. (medium / high — mitigation: org-scoped queries + two-org negative tests in the same PR that adds persistence)
- Once native widgets exist, the previous user's or tenant's announcements, faults and vote counts can stay on the home screen after logout. (medium / medium — mitigation: native teardown on session change)
- RLS isolation regressions go undetected while the penetration tests stay quarantined. (medium / high — mitigation: move them into the gated RLS lane before 2027-02-19)

## Open questions

- Which table is meant to back `list_portal_connections` and `list_portal_inquiries`? No `portal_connections`/`portal_inquiries` migration was found — only `portal_webhook_events` (00219) and `government_portal_connections` (a different domain), so the api-handlers finding's "real backing table" is unconfirmed.
- Does any client call the `/integrations` portal routes, or has any external portal been given a `/integrations/webhooks/portal/{id}` URL?
- `portal_webhook_events` has no RLS and its dedup key `(portal, event_type, external_id)` has no tenant component: can two orgs' events collide in `routes/portal_webhooks.rs`?
- Are the cargo-deny advisories targeted by open PR #4031 still present on dev?
- Is `crates/integrations::WorkflowExecutor` used in production? No server consumer found via grep.

## Decisions needed

- Ship the integrations portal-connection surface, or unmount it in favour of `routes/portal_webhooks.rs` — owner: pm-tech-lead.
- Portal webhook secrets: keep one global secret or issue one per connection/tenant — owner: pm-tech-lead.

# pm-integration — 2026-12-31

## Summary

Static read: the `sso/` split (from `sso.rs` monolith into a `sso/` directory) adds no new endpoint on reality-server's side — the SSO consumer still calls api-server's `/oauth/authorize`, `/oauth/token`, `/userinfo`, and `/oauth/introspect`. Userinfo fields match and the PM client has a timeout. PR #4345's link marker lives in the shared users table — no api-server source reference was found. Syndication (PR #4311) is **not end-to-end**: the builder is wired, but there is no outbound portal client; PUBLISH/UPDATE jobs still end FAILED. #4349 is CI/devops scope, not integration.

## Next actions

1. **[high]** Decide whether external portal syndication is in scope; if not, stop offering/enqueuing unsupported portals and do not retry this permanent failure — owner: pm-product-owner.
2. **[medium]** Add a cross-service contract check for userinfo/token/introspection (api-server `OAuthUserInfoResponse` and reality-server `SsoUserInfo` are separate hand-written structs) — owner: pm-qa.
3. **[medium]** Specify PM token lifecycle on Reality logout; no call to `/api/v1/oauth/revoke` found in reality-server/src — owner: pm-security.
4. **[low]** Reconcile `watch-reality-server-routes-sso` in sprint-status.yaml: `sso.rs` is now a `sso/` directory (largest non-test file sessions.rs 730 lines) — owner: pm-scrum-master.

## Risks

- **High/High:** No outbound syndication portal client — users expecting external listings get FAILED jobs.
- **Medium/Medium:** PM staff / platform principals in shared users table cannot sign in to Reality via SSO (deliberate security rule — needs confirmation + user-facing error).
- **Medium/Medium:** PM tokens stay valid after Reality logout until they expire.
- **Low/High:** First-party JWT iss/aud validation gap across api-server and reality-server (open issue #3427; not re-verified this run).

## Open questions

- Should PM staff (managers, agents) be able to use Reality SSO at all, and who resolves `user_merge_collisions` rows?
- Does reality-server store or use the PM refresh token? Not seen in exchange/web/mobile/session_mgmt handlers; sessions.rs not checked.
- Is a real portal client (SReality, Bezrealitky) planned, and are there credentials or API agreements for it?
- Signup toggle (#4305), listing clamps, workflow import (#4312), FCM eviction (#4300) not reviewed this run — does any need an integration read?

## Decisions needed

- External portal syndication: build the client or mark the feature unavailable (owner: pm-product-owner).
- PM token revocation on Reality logout (owner: pm-security).

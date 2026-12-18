# SSO failure-mode matrix

How Reality Portal SSO behaves when a dependency fails. Reality Portal
authenticates through the api-server (Property Management, "PM") OAuth provider
and consumes the session on **reality-server** (`:8081`). This document is the
source of truth for three failure modes that integrators repeatedly get wrong:

1. **DB-out fail-safe** — what each session endpoint does when the portal
   database is transiently unreachable.
2. **Refresh / revocation cache invalidation** — how a PM-side logout or token
   revocation propagates through the 60 s token-validation cache.
3. **Logout revoke semantics** — what `logout` and `sync` actually tear down,
   and what they guarantee to the caller.

It is grounded in the implementation under
[`backend/servers/reality-server/src/routes/sso/`](../../backend/servers/reality-server/src/routes/sso/)
and [`backend/servers/reality-server/src/state.rs`](../../backend/servers/reality-server/src/state.rs).
For the broader "when is a 401 permanent vs transient" contract and the
reality-web client half, see
[README.md → SSO Session: the transient-vs-permanent 401 contract](README.md#sso-session-the-transient-vs-permanent-401-contract).

## The one invariant

> A `401`/`403` means the presented credential is **genuinely rejected** — the
> caller MUST clear it and log out. A `5xx` or transport error means the
> dependency **could not answer** — the credential may still be valid, so the
> caller MUST keep the session and retry. A backend/DB outage is NEVER
> collapsed into a `401`.

Every row below is a consequence of that invariant.

## 1. DB-out fail-safe

The portal session store is PostgreSQL-backed (`SessionService`,
`state.rs`). Session lookups distinguish two error classes via
[`SessionLookupError`](../../backend/servers/reality-server/src/state.rs):

| Variant | Meaning | HTTP status |
|---|---|---|
| `NotFound` | Session row (or its user) is missing/expired — a genuine auth failure | `401` |
| `Backend(e)` | DB/infrastructure failure — validity **unknown** | `500` (retryable) |

The mapping lives in `session_lookup_status()` (`mod.rs`). Both read endpoints
route their errors through it:

| Endpoint | Auth | DB unreachable → | Session genuinely gone → |
|---|---|---|---|
| `GET /api/v1/sso/session` (`get_session`) | `portal_session` | `500` — retryable, keep session | `401` |
| `POST /api/v1/sso/refresh` (`refresh_session`) | `portal_session` | `500` — retryable, keep session | `401` |

> **History.** Before #4125 both endpoints collapsed every `session_service`
> error to `401` (`.map_err(|_| StatusCode::UNAUTHORIZED)`), so a transient DB
> blip reported *every holder of a valid session* as unauthenticated and
> triggered a portal-wide re-auth storm. `session_lookup_status` fixed that; the
> regression test is `session_lookup_status_*` in
> [`routes/sso/tests.rs`](../../backend/servers/reality-server/src/routes/sso/tests.rs).

The same fail-safe is mirrored on the **sync** path (`sync_session`): when a
supplied `portal_session` is refreshed and the refresh hits
`SessionLookupError::Backend`, sync returns `500 session_refresh_failed`
rather than falling through to the mint path — otherwise a DB outage would
silently create a **duplicate** live session for a session that may still be
valid (finding `code-review-reality-server-sync-backend-err-dupe-session`). A
genuine `NotFound` on that path is the normal "session rotated/expired" case and
mints a new session.

## 2. Refresh / revocation cache invalidation

PM token introspection results are cached for **60 s**
(`introspect_pm_token_inner`, Epic 104.2) to spare the PM API. Two guards keep
that cache from either hiding a revocation or amplifying an outage:

**Negative-cache poisoning guard.** Only a *successful* (HTTP 2xx) introspection
is cached. RFC 7662 reports a genuinely inactive token as a 2xx carrying
`{"active": false}`, so a real "inactive" verdict is always recorded. A non-2xx
response (PM 5xx outage, 502/504 gateway, transport error) returns an error and
is **not** cached — a transient PM outage therefore cannot deny every session
presenting a token for the full TTL.

**Force-refresh on revocation-propagation paths.** A stale *positive*
(`active=true`) entry written before a token was revoked would otherwise mask
the revocation for up to 60 s. `sync_session` — whose whole job is to carry a
PM-side logout/revocation through to the portal session — calls
`introspect_pm_token_fresh` (which evicts the cache entry *before* the read via
`force_refresh`), not the plain cached `introspect_pm_token`. Revocation is thus
observed immediately instead of up to a minute late (finding
`code-review-reality-server-sso-token-cache-no-invalidate`). Eviction is itself
fail-safe: combined with the poisoning guard it can only drop a stale entry,
never install a bad one.

| Path | Introspection used | Cache behavior |
|---|---|---|
| `exchange_pm_token`, `create_mobile_sso_token` | `introspect_pm_token` (cached) | reads cache; populates on 2xx only |
| `sync_session` | `introspect_pm_token_fresh` (evict-then-read) | forces live re-check so revocation is seen now |

## 3. Logout revoke semantics

| Operation | What it tears down | Guarantee |
|---|---|---|
| `POST /api/v1/sso/logout` (`sso_logout`) | Deletes the current portal session (`invalidate_session`) and clears the `portal_session` cookie | `401` if no cookie presented; `500` if the delete fails (cookie is **not** cleared on a failed delete — caller retries); `200` only when the session is actually gone |
| `POST /api/v1/sso/sync` with inactive PM token (`sync_session`) | Invalidates the supplied `portal_session` when PM reports the token inactive | See `inactive_pm_token_response` below |
| `SessionService::invalidate_other_sessions` | Revokes all of a user's sessions except an optional keep-token (e.g. after password change); `keep_token = None` revokes all | Cross-tenant by design (global `portal_sessions` identity table) |

`inactive_pm_token_response` (`mod.rs`) never claims a false logout:

| Invalidation outcome | Response | Meaning for caller |
|---|---|---|
| no `portal_session` supplied (`None`) | `401 pm_session_expired` | nothing to tear down; PM session is dead |
| invalidation succeeded (`Some(Ok)`) | `401 pm_session_expired` | portal session invalidated |
| invalidation **failed** (`Some(Err)`) | `500 session_invalidation_failed` | portal session could **not** be torn down — caller keeps the live session and retries; the SSO session is NOT falsely reported dead |

## Endpoint × failure matrix (full)

| Endpoint | Credential | `400` | `401`/`403` | `500` | `503` |
|---|---|---|---|---|---|
| `GET /sso/session` | `portal_session` cookie | — | missing/expired session | DB unreachable (retry) | — |
| `POST /sso/refresh` | `portal_session` cookie | — | missing/expired session | DB unreachable (retry) | — |
| `POST /sso/logout` | `portal_session` cookie | — | no cookie | session delete failed (retry) | — |
| `POST /sso/exchange` | PM token (body) | PM rejected introspection | PM token inactive | user/session create failed | PM unreachable (retry) |
| `POST /sso/mobile/token` | PM token (body) | PM rejected introspection | PM token inactive | token create failed | PM unreachable (retry) |
| `POST /sso/mobile/validate` | one-time SSO token (body) | — | unknown/consumed/expired token | user/session create failed | — |
| `POST /sso/sync` | PM token (+ optional `portal_session`) | PM rejected introspection | PM session expired/inactive | invalidation / refresh / persistence failed (retry) | PM unreachable (retry) |

Notes:

- On `exchange`, `mobile/token` and `sync`, a transient PM **outage** is a
  retryable `503`; a genuine PM **rejection** is a sanitized `400`. The raw PM
  response body is logged server-side only and never reaches the caller
  (log-then-generic, `sso_callback_pm_call_error` / `errors.rs`).
- A client wanting true transient-vs-permanent resolution on these JSON
  endpoints should branch on the status code (and, where ambiguous, the error
  body), exactly as reality-web's auth context does.

## Integrator checklist

- Treat `401`/`403` — and only `401`/`403` — as a dead credential: log out.
- Treat `5xx`/`503` and transport failures as retryable: keep the session.
- To force a PM logout to propagate to the portal, call `POST /sso/sync` with
  the PM token (and the `portal_session` if you hold it) — it evicts the token
  cache and tears the portal session down synchronously.
- When you own a server endpoint, never answer a backend/DB outage with `401`.

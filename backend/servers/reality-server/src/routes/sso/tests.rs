// ============ Shared test support ============

#[cfg(test)]
mod test_support {
    /// Assert that the serialized SSO error `body` contains none of `needles`.
    ///
    /// The SSO JSON error surface must never echo raw upstream / provider / DB
    /// detail back to an unauthenticated caller. Every "no-leak" regression test
    /// serializes the response body and asserts each sensitive fragment is
    /// absent; factored here so the call sites across the sanitization,
    /// pm-call-error and persistence modules share one assertion instead of each
    /// re-spelling the serialize + `!contains` dance.
    pub(super) fn assert_body_omits<T: serde::Serialize>(body: &T, needles: &[&str]) {
        let serialized = serde_json::to_string(body).expect("serialize SsoError");
        for needle in needles {
            assert!(
                !serialized.contains(needle),
                "raw error detail `{needle}` leaked into client body: {serialized}"
            );
        }
    }
}

// ============ PM-role derivation security tests (#2249) ============

#[cfg(test)]
mod pm_role_derivation_tests {
    use super::super::derive_pm_roles;
    use super::super::role_mapping::{self, portal_roles};

    fn scope(roles: &[&str]) -> String {
        roles
            .iter()
            .map(|r| format!("role:{r}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Map the derived PM roles to a portal role the same way the handler does
    /// (highest privilege wins), so the tests assert on the security-relevant
    /// outcome — the granted portal role — not just the raw role list.
    fn portal_role_for(roles: &[String]) -> &'static str {
        roles
            .iter()
            .map(|r| role_mapping::map_pm_role_to_portal(r))
            .max_by_key(|r| match *r {
                portal_roles::AGENT => 4,
                portal_roles::PROPERTY_OWNER => 3,
                portal_roles::VERIFIED_USER => 2,
                _ => 1,
            })
            .unwrap_or(portal_roles::USER)
    }

    /// Regression (#2249): an active but role-less PM token (empty scope) must
    /// NOT let a client self-assign an elevated role via `request.roles`. The
    /// old `.or_else(|| request.roles)` fallback made this an escalation vector
    /// — `real_estate_agent` maps to the highest-privilege AGENT portal role.
    #[test]
    fn client_roles_cannot_expand_empty_scope() {
        let requested = vec!["real_estate_agent".to_string()];
        let derived = derive_pm_roles(None, Some(&requested));
        assert!(
            derived.is_empty(),
            "client-supplied roles must not seed roles from an empty scope: {derived:?}"
        );
        assert_eq!(
            portal_role_for(&derived),
            portal_roles::USER,
            "empty scope + client agent request must map to the lowest-privilege USER role"
        );
    }

    /// A token whose scope does not carry `real_estate_agent` must not be
    /// upgradable to the AGENT portal role by the client asking for it — the
    /// client set can only intersect, never union.
    #[test]
    fn client_roles_cannot_add_unheld_role() {
        let token_scope = scope(&["manager"]);
        let requested = vec!["real_estate_agent".to_string(), "manager".to_string()];
        let derived = derive_pm_roles(Some(&token_scope), Some(&requested));
        assert_eq!(derived, vec!["manager".to_string()]);
        assert_ne!(
            portal_role_for(&derived),
            portal_roles::AGENT,
            "client must not be able to add the higher-privilege agent role"
        );
        assert_eq!(portal_role_for(&derived), portal_roles::PROPERTY_OWNER);
    }

    /// Intended behaviour is preserved: the client MAY narrow the authoritative
    /// scope set to a lower-privilege subset.
    #[test]
    fn client_roles_may_narrow_scope() {
        let token_scope = scope(&["real_estate_agent", "manager"]);
        let requested = vec!["manager".to_string()];
        let derived = derive_pm_roles(Some(&token_scope), Some(&requested));
        assert_eq!(derived, vec!["manager".to_string()]);
        assert_eq!(portal_role_for(&derived), portal_roles::PROPERTY_OWNER);
    }

    /// With no client filter, the authoritative scope roles pass through intact.
    #[test]
    fn no_client_filter_uses_scope_roles() {
        let token_scope = scope(&["real_estate_agent"]);
        let derived = derive_pm_roles(Some(&token_scope), None);
        assert_eq!(derived, vec!["real_estate_agent".to_string()]);
        assert_eq!(portal_role_for(&derived), portal_roles::AGENT);
    }

    /// An empty client filter intersects to nothing (defensive: no accidental
    /// "empty means all" behaviour).
    #[test]
    fn empty_client_filter_yields_no_roles() {
        let token_scope = scope(&["real_estate_agent"]);
        let requested: Vec<String> = vec![];
        let derived = derive_pm_roles(Some(&token_scope), Some(&requested));
        assert!(derived.is_empty(), "empty filter must intersect to nothing");
        assert_eq!(portal_role_for(&derived), portal_roles::USER);
    }
}

#[cfg(test)]
mod sync_session_invalidation_tests {
    use super::super::inactive_pm_token_response;
    use axum::http::StatusCode;

    /// Security regression: when the PM token is inactive and the portal
    /// session invalidation FAILS, the handler must NOT report the session as
    /// invalidated. It must surface a 500 so the caller does not trust a false
    /// "portal session invalidated" signal while the session is still live.
    #[test]
    fn invalidation_failure_is_surfaced_not_swallowed() {
        let result = Some(Err(anyhow::anyhow!("redis down")));
        let (status, err) = inactive_pm_token_response(result);
        assert_eq!(
            status,
            StatusCode::INTERNAL_SERVER_ERROR,
            "a failed invalidation must not masquerade as a successful 401"
        );
        assert_eq!(err.error, "session_invalidation_failed");
    }

    /// A successful invalidation reports the PM session as expired (401).
    #[test]
    fn successful_invalidation_reports_pm_session_expired() {
        let (status, err) = inactive_pm_token_response(Some(Ok(())));
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(err.error, "pm_session_expired");
    }

    /// No portal session supplied: nothing to invalidate, still a 401.
    #[test]
    fn no_portal_session_reports_pm_session_expired() {
        let (status, err) = inactive_pm_token_response(None);
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(err.error, "pm_session_expired");
    }
}

#[cfg(test)]
mod session_lookup_status_tests {
    use super::super::session_lookup_status;
    use crate::state::SessionLookupError;
    use axum::http::StatusCode;

    /// Regression (code-review finding
    /// `code-review-reality-server-sso-session-401-on-db-error`): a genuine
    /// backend/infrastructure failure (e.g. the database is transiently
    /// unreachable) during `get_session` / `refresh_session` must map to a
    /// `500`, NOT a `401`.
    ///
    /// Before the fix both handlers did `.map_err(|_| StatusCode::UNAUTHORIZED)`,
    /// collapsing every error — including a transient DB error — into `401`.
    /// That reported every holder of a *valid* session as unauthenticated and
    /// triggered a portal-wide re-authentication storm on each DB blip.
    #[test]
    fn backend_error_maps_to_500_not_401() {
        let err = SessionLookupError::Backend(anyhow::anyhow!(
            "Database error: pool timed out while waiting for a connection"
        ));
        assert_eq!(
            session_lookup_status(&err),
            StatusCode::INTERNAL_SERVER_ERROR,
            "a transient backend/DB error must surface as 500 (retryable), \
             not 401 — a 401 forces needless mass re-authentication"
        );
    }

    /// A genuinely missing/expired session (or missing user) is the only case
    /// that maps to `401 Unauthorized`.
    #[test]
    fn not_found_maps_to_401() {
        assert_eq!(
            session_lookup_status(&SessionLookupError::NotFound),
            StatusCode::UNAUTHORIZED,
        );
    }
}

#[cfg(test)]
mod sso_callback_error_sanitization_tests {
    use super::super::errors::sso_callback_sanitized_error;
    use super::super::{invalid_redirect_uri_response, sso_callback_internal_error};
    use axum::http::StatusCode;

    /// Security regression (code-review finding
    /// `code-review-reality-server-sso-error-detail-leak`): the `/api/v1/sso/login`
    /// redirect-uri guard must NOT echo the rejection reason to the client.
    ///
    /// Before the fix the handler built
    /// `SsoError::new("invalid_redirect_uri", &err)`, where `err` is the raw
    /// reason from `check_redirect_uri_allowed`. That reason reflects the
    /// attacker-supplied redirect input (raw scheme/origin), wraps the
    /// underlying `url`-crate parse error for a malformed URL
    /// (`invalid URL: <ParseError>`), and discloses that an allowlist governs
    /// post-SSO redirects — none of which may reach an unauthenticated caller.
    /// The sanitized mapping must log the full reason server-side and return
    /// ONLY a fixed, generic message under the stable `invalid_redirect_uri` code.
    #[test]
    fn rejected_redirect_uri_detail_is_not_leaked_to_client_body() {
        // Representative rejection reason exactly as `check_redirect_uri_allowed`
        // produces it for an off-allowlist absolute redirect target.
        let reason = "origin 'https://evil.attacker.example' is not in the allowlist".to_string();

        let (status, body) = invalid_redirect_uri_response(&reason);

        // Status/code are preserved for the client...
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "invalid_redirect_uri");
        // ...the generic client message is returned verbatim...
        assert_eq!(
            body.0.error_description.as_deref(),
            Some("The requested redirect target is not permitted."),
        );
        // ...and no fragment of the rejection reason reaches the client body
        // (reflected origin, allowlist-mechanism disclosure, url-parse detail).
        super::test_support::assert_body_omits(
            &body.0,
            &[
                "evil.attacker.example",
                "allowlist",
                "origin",
                "invalid URL",
                "not allowed",
            ],
        );
    }

    /// Security regression (code-review finding
    /// `code-review-reality-server-sso-cb-upstream-err-leak`): the two upstream
    /// calls in `sso_callback` — the PM OAuth token exchange and the PM userinfo
    /// fetch — must NOT surface the raw upstream/provider error to the client.
    ///
    /// Before the fix the handler built
    /// `SsoError::new("token_exchange_failed", &e.to_string())`, where `e`
    /// wraps the verbatim provider response body (see
    /// `exchange_code_for_tokens` / `get_user_info`). That body routinely
    /// carries provider-internal detail — OAuth client ids, internal endpoint
    /// paths, misconfiguration hints — none of which may reach an
    /// unauthenticated SSO caller. The sanitized mapping must log the full
    /// detail server-side and return ONLY the fixed, generic `client_message`.
    #[test]
    fn upstream_provider_error_is_not_leaked_to_client_body() {
        // Representative upstream error text carrying provider-internal detail,
        // exactly as `exchange_code_for_tokens` would wrap a PM OAuth 4xx body.
        let raw = "Token exchange failed: {\"error\":\"invalid_client\",\
                   \"error_description\":\"client secret for client_id \
                   reality-portal-prod rejected by issuer https://pm-oauth.internal/token\"}";

        let (status, body) = sso_callback_sanitized_error(
            StatusCode::BAD_REQUEST,
            "token_exchange_failed",
            "Could not complete sign-in with the identity provider",
            &raw,
        );

        // Status is preserved (upstream failures stay a 400 for the client)...
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "token_exchange_failed");
        // ...the generic client message is returned verbatim...
        assert_eq!(
            body.0.error_description.as_deref(),
            Some("Could not complete sign-in with the identity provider"),
        );
        // ...and no fragment of the raw upstream error reaches the client body.
        super::test_support::assert_body_omits(
            &body.0,
            &[
                "invalid_client",
                "client secret",
                "reality-portal-prod",
                "pm-oauth.internal",
            ],
        );
    }

    /// Security regression: a DB/sqlx error surfaced by an SSO-callback
    /// persistence step (user upsert, session creation) must be mapped to a
    /// 500 whose body carries ONLY a generic message. Before the fix the
    /// handler passed `&e.to_string()` straight into the `SsoError` body,
    /// leaking Postgres schema/driver detail (table, column and constraint
    /// names) to an unauthenticated SSO caller.
    #[test]
    fn db_error_detail_is_not_leaked_to_client_body() {
        // Representative sqlx/Postgres error text carrying schema detail.
        let raw = "error returned from database: null value in column \
                   \"portal_users.sso_subject\" violates not-null constraint";

        let (status, body) = sso_callback_internal_error(
            "user_create_failed",
            "Failed to create or update user",
            &raw,
        );

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body.0.error, "user_create_failed");
        // The generic client message is returned verbatim...
        assert_eq!(
            body.0.error_description.as_deref(),
            Some("Failed to create or update user"),
        );
        // ...and no fragment of the raw DB error reaches the client body.
        super::test_support::assert_body_omits(&body.0, &["portal_users", "not-null", "column"]);
    }
}

/// Regression: PM introspection outages must NOT poison the negative
/// (`active=false`) token-validation cache.
///
/// Before the fix, a non-2xx response from the PM introspection endpoint wrote
/// `active=false` into the 60 s cache, so every session presenting that token
/// was denied for the full TTL during a transient PM 5xx outage. These tests
/// exercise the DB-free introspection core against a stubbed PM endpoint.
#[cfg(test)]
mod introspect_negcache_tests {
    use super::super::pm_client::introspect_pm_token_inner;
    use crate::state::TokenValidationCache;
    use axum::{http::StatusCode, routing::post, Router};

    /// Spin a throwaway HTTP server on 127.0.0.1 that answers every POST with a
    /// fixed status + body, and return its introspection URL.
    async fn spawn_pm_stub(status: StatusCode, body: &'static str) -> String {
        let app = Router::new().route("/introspect", post(move || async move { (status, body) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}/introspect")
    }

    /// A PM 5xx (introspection outage) must return an error AND leave the cache
    /// untouched — no negative entry to deny the token for the next 60 s.
    #[tokio::test]
    async fn pm_5xx_does_not_poison_negative_cache() {
        let url = spawn_pm_stub(StatusCode::SERVICE_UNAVAILABLE, "pm down").await;
        let cache = TokenValidationCache::new(60, 100);
        let token = "tok-under-outage";

        let result = introspect_pm_token_inner(
            &cache,
            &reqwest::Client::new(),
            &url,
            "cid",
            "secret",
            token,
            false,
        )
        .await;
        assert!(result.is_err(), "a PM 5xx must surface as an error");

        assert!(
            cache.get(token).await.is_none(),
            "an introspection outage must NOT write a negative cache entry",
        );
    }

    /// A PM 502 gateway error is likewise indeterminate and must not be cached.
    #[tokio::test]
    async fn pm_502_does_not_poison_negative_cache() {
        let url = spawn_pm_stub(StatusCode::BAD_GATEWAY, "bad gateway").await;
        let cache = TokenValidationCache::new(60, 100);
        let token = "tok-gateway-error";

        let result = introspect_pm_token_inner(
            &cache,
            &reqwest::Client::new(),
            &url,
            "cid",
            "secret",
            token,
            false,
        )
        .await;
        assert!(result.is_err());
        assert!(
            cache.get(token).await.is_none(),
            "a gateway error must NOT write a negative cache entry",
        );
    }

    /// A genuine inactive verdict arrives as HTTP 2xx per RFC 7662 — that IS
    /// cacheable, so repeated presentations of a truly-inactive token are still
    /// short-circuited by the cache.
    #[tokio::test]
    async fn genuine_inactive_is_cached() {
        let url = spawn_pm_stub(StatusCode::OK, r#"{"active":false}"#).await;
        let cache = TokenValidationCache::new(60, 100);
        let token = "tok-really-inactive";

        let result = introspect_pm_token_inner(
            &cache,
            &reqwest::Client::new(),
            &url,
            "cid",
            "secret",
            token,
            false,
        )
        .await
        .expect("2xx introspection must succeed");
        assert!(!result.active, "body says inactive");

        let cached = cache.get(token).await.expect("genuine inactive is cached");
        assert!(!cached.active);
    }

    /// A genuine active verdict is cached as active.
    #[tokio::test]
    async fn genuine_active_is_cached() {
        let url = spawn_pm_stub(StatusCode::OK, r#"{"active":true,"sub":"u-1"}"#).await;
        let cache = TokenValidationCache::new(60, 100);
        let token = "tok-active";

        let result = introspect_pm_token_inner(
            &cache,
            &reqwest::Client::new(),
            &url,
            "cid",
            "secret",
            token,
            false,
        )
        .await
        .expect("2xx introspection must succeed");
        assert!(result.active);

        let cached = cache.get(token).await.expect("active result is cached");
        assert!(cached.active);
        assert_eq!(cached.sub.as_deref(), Some("u-1"));
    }
}

// ============ Token-cache invalidation tests (pm-security) ============
//
// Regression guard for finding
// `code-review-reality-server-sso-token-cache-no-invalidate`: the SSO token
// validation cache short-circuits PM introspection for up to its 60 s TTL, but
// had no invalidation path — a token cached as `active=true` stayed "valid" for
// the whole TTL even after PM revoked it. `introspect_pm_token_inner`'s
// `force_refresh` flag (used by the `sync_session` revocation-propagation path
// via `introspect_pm_token_fresh`) evicts the stale entry BEFORE the cache read
// so revocation is observed immediately. These tests are DB-free: they drive the
// introspection core directly against a stubbed PM endpoint whose verdict flips
// from active to inactive, proving (a) the stale positive is evicted and the
// live revoked state is observed under `force_refresh`, and (b) the contrast —
// without it a cached positive short-circuits PM, which is exactly the stale
// behaviour the sync path must not exhibit.
#[cfg(test)]
mod token_cache_invalidation_tests {
    use super::super::pm_client::introspect_pm_token_inner;
    use crate::state::TokenValidationCache;
    use axum::{extract::State, http::StatusCode, routing::post, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    /// Spin a PM introspection stub whose verdict flips from `active=true` on the
    /// first call to `active=false` on every call after — modelling a token that
    /// is live when first validated and then revoked in PM. Returns the
    /// introspection URL and a hit counter so tests can assert whether PM was
    /// actually re-called (cache bypassed) or short-circuited (cache served).
    async fn spawn_flipping_pm_stub() -> (String, Arc<AtomicUsize>) {
        let counter = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/introspect",
                post(|State(counter): State<Arc<AtomicUsize>>| async move {
                    let n = counter.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        (StatusCode::OK, r#"{"active":true,"sub":"u-1"}"#)
                    } else {
                        (StatusCode::OK, r#"{"active":false}"#)
                    }
                }),
            )
            .with_state(counter.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/introspect"), counter)
    }

    /// The core guard: a token cached as active (a stale positive after PM
    /// revokes it) must be EVICTED and re-checked when `force_refresh` is set, so
    /// the revocation is observed immediately instead of after the full TTL.
    #[tokio::test]
    async fn force_refresh_evicts_stale_positive_and_observes_revocation() {
        let (url, hits) = spawn_flipping_pm_stub().await;
        let cache = TokenValidationCache::new(60, 100);
        let client = reqwest::Client::new();
        let token = "tok-revoked-after-cache";

        // 1. First introspection (cached path) records the live active verdict.
        let first = introspect_pm_token_inner(&cache, &client, &url, "cid", "secret", token, false)
            .await
            .expect("first introspection succeeds");
        assert!(first.active, "PM initially reports the token active");
        assert!(
            cache.get(token).await.map(|c| c.active).unwrap_or(false),
            "the active verdict is cached — this is the stale-positive that would \
             otherwise outlive a revocation for the TTL",
        );

        // 2. The token is now revoked in PM. A cached read would still return the
        //    stale `active=true`; `force_refresh` must evict it first and re-call
        //    PM, which now reports the token inactive.
        let second = introspect_pm_token_inner(&cache, &client, &url, "cid", "secret", token, true)
            .await
            .expect("second introspection succeeds");
        assert!(
            !second.active,
            "force_refresh must evict the stale positive and observe the revoked token",
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            2,
            "force_refresh must actually re-call PM, not short-circuit on the cache",
        );

        // 3. The evicted entry is replaced with the authoritative inactive
        //    verdict (a genuine `active=false` is cacheable per RFC 7662).
        assert!(
            !cache
                .get(token)
                .await
                .expect("the refreshed verdict is cached")
                .active,
            "after the forced refresh the cache reflects the live inactive state",
        );
    }

    /// Contrast: WITHOUT `force_refresh` a cached positive short-circuits PM —
    /// the exact stale-token behaviour the revocation path must avoid. Pins the
    /// baseline so the force-refresh guard above is meaningful (proves the stub's
    /// flip is real and that the cache really would hide the revocation).
    #[tokio::test]
    async fn cached_positive_short_circuits_without_force_refresh() {
        let (url, hits) = spawn_flipping_pm_stub().await;
        let cache = TokenValidationCache::new(60, 100);
        let client = reqwest::Client::new();
        let token = "tok-cached-positive";

        let first = introspect_pm_token_inner(&cache, &client, &url, "cid", "secret", token, false)
            .await
            .expect("first introspection succeeds");
        assert!(first.active);

        // The token has been revoked in PM (the stub would now say inactive), but
        // the cached positive is served without a second PM call.
        let second =
            introspect_pm_token_inner(&cache, &client, &url, "cid", "secret", token, false)
                .await
                .expect("second introspection succeeds");
        assert!(
            second.active,
            "a cached positive is served verbatim — PM is not re-consulted",
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "PM must be called exactly once; the cache served the second read",
        );
    }

    /// The cache primitive itself: `invalidate` removes a stored entry so a
    /// subsequent `get` is a miss. Direct unit coverage of the (previously
    /// dead-code) eviction method the revocation path now relies on.
    #[tokio::test]
    async fn invalidate_evicts_a_cached_entry() {
        let cache = TokenValidationCache::new(60, 100);
        let token = "tok-to-evict";

        cache.set(token, true, Some("u-9".to_string()), None).await;
        assert!(
            cache.get(token).await.is_some(),
            "entry is present after set",
        );

        cache.invalidate(token).await;
        assert!(
            cache.get(token).await.is_none(),
            "invalidate must evict the entry so the next lookup is a miss",
        );
    }
}

// ============ PM-unreachable classification tests (pm-integration) ============
//
// Regression guard for the SSO graceful-fail contract: a PM identity-provider
// *outage* (connect refused / DNS failure / TLS handshake failure / the
// connect- or request-timeout firing) during the OAuth callback must surface as
// a retryable `503 Service Unavailable`, NOT a `400 Bad Request`. Before this
// fix every `exchange_code_for_tokens` / `get_user_info` failure — transport
// outage and genuine OAuth rejection alike — mapped to `400`, telling the
// browser the sign-in request itself was malformed and not to retry while PM
// was merely down (task pm-integration-pm-api-client-timeout).
#[cfg(test)]
mod pm_unreachable_classify_tests {
    use super::super::errors::pm_call_failed_unreachable;
    use std::time::Duration;

    /// A real reqwest transport failure (connection refused — nothing listens on
    /// 127.0.0.1:1) must be classified as "PM unreachable" so the callback
    /// returns 503.
    #[tokio::test]
    async fn connection_refused_is_unreachable() {
        let transport_err = reqwest::Client::new()
            .get("http://127.0.0.1:1/token")
            .timeout(Duration::from_millis(500))
            .send()
            .await
            .expect_err("nothing listens on port 1 — send must fail at transport");
        let err = anyhow::Error::from(transport_err);
        assert!(
            pm_call_failed_unreachable(&err),
            "a connect/transport failure must be classified PM-unreachable (-> 503): {err:#}",
        );
    }

    /// A genuine upstream OAuth rejection — PM answered with a non-2xx body, which
    /// the helpers wrap as a plain `anyhow!` string with no reqwest transport
    /// source — is the caller's problem (bad/expired auth code) and must stay a
    /// 400, i.e. NOT be classified unreachable.
    #[test]
    fn upstream_rejection_is_not_unreachable() {
        let err = anyhow::anyhow!("Token exchange failed: {{\"error\":\"invalid_grant\"}}");
        assert!(
            !pm_call_failed_unreachable(&err),
            "a genuine PM 4xx rejection must stay a 400, not be treated as an outage",
        );
    }
}

// ===== sso_callback_pm_call_error branch tests (shared PM-call mapping) =====
//
// `sso_callback_pm_call_error` consolidates the two identical PM-call failure
// mappings in `sso_callback` (token exchange + userinfo). These guard its two
// branches: a transport outage becomes a retryable 503
// `identity_provider_unavailable`; any other failure stays a 400 under the
// caller-supplied fallback code/message. Both paths must keep the underlying
// error out of the client body (delegated to `sso_callback_sanitized_error`).
#[cfg(test)]
mod sso_callback_pm_call_error_tests {
    use super::super::sso_callback_pm_call_error;
    use axum::http::StatusCode;
    use std::time::Duration;

    /// A transport outage (connect refused) maps to a retryable 503 with the
    /// shared `identity_provider_unavailable` code — NOT the caller's 400
    /// fallback.
    #[tokio::test]
    async fn transport_outage_maps_to_503_regardless_of_fallback() {
        let transport_err = reqwest::Client::new()
            .get("http://127.0.0.1:1/token")
            .timeout(Duration::from_millis(500))
            .send()
            .await
            .expect_err("nothing listens on port 1 — send must fail at transport");
        let err = anyhow::Error::from(transport_err);

        let (status, body) = sso_callback_pm_call_error(
            err,
            "token_exchange_failed",
            "Could not complete sign-in with the identity provider",
        );

        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.0.error, "identity_provider_unavailable");
    }

    /// A genuine upstream rejection (no transport source) stays a 400 under the
    /// caller-supplied fallback code/message, and no raw error detail leaks.
    #[test]
    fn upstream_rejection_uses_400_fallback_without_leaking_detail() {
        let err = anyhow::anyhow!(
            "Failed to get user info: {{\"error\":\"invalid_token\",\
             \"hint\":\"issuer https://pm-oauth.internal rejected sub u-42\"}}"
        );

        let (status, body) = sso_callback_pm_call_error(
            err,
            "user_info_failed",
            "Could not retrieve your profile from the identity provider",
        );

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "user_info_failed");
        assert_eq!(
            body.0.error_description.as_deref(),
            Some("Could not retrieve your profile from the identity provider"),
        );
        super::test_support::assert_body_omits(&body.0, &["invalid_token", "pm-oauth.internal"]);
    }
}

// ===== PM introspection 5xx outage → retryable 503 (not invalid_token) =====
//
// Regression guard for finding
// `code-review-reality-server-sso-outage-401-conflation`: a TRANSIENT PM-side
// introspection outage — a 5xx / 502 / 504 introspection *response* — must be
// surfaced to the mobile SSO (`create_mobile_sso_token`) and exchange handlers
// as a retryable `503`, NOT collapsed into a genuine invalid-token verdict (a
// `4xx`). `introspect_pm_token_inner` deliberately returns an `Err` WITHOUT
// caching on any non-2xx response because such a response "tells us nothing
// about the token's real state"; before the fix the handler discarded that
// distinction (the non-2xx error carried no typed status), so during a
// transient PM outage a client holding a *valid* token got a `4xx` and could be
// forced into a spurious re-login. These tests drive the real seam —
// `introspect_pm_token_inner` against a stubbed PM endpoint, then the shared
// `sso_callback_pm_call_error` mapper the mobile/exchange handlers use — and use
// only the pre-existing symbols, so the 5xx cases FAIL before the fix (they
// mapped to the `4xx` fallback) and pass after it.
#[cfg(test)]
mod pm_introspection_outage_maps_to_retryable_tests {
    use super::super::pm_client::introspect_pm_token_inner;
    use super::super::sso_callback_pm_call_error;
    use crate::state::TokenValidationCache;
    use axum::{http::StatusCode, routing::post, Router};

    /// Spin a throwaway PM introspection stub answering every POST with a fixed
    /// status + body, and return its introspection URL.
    async fn spawn_pm_stub(status: StatusCode, body: &'static str) -> String {
        let app = Router::new().route("/introspect", post(move || async move { (status, body) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}/introspect")
    }

    /// Introspect against a stub returning `status` and return the resulting
    /// error (every non-2xx introspection surfaces as an `Err`).
    async fn introspect_err(status: StatusCode) -> anyhow::Error {
        let url = spawn_pm_stub(status, "pm outage body").await;
        let cache = TokenValidationCache::new(60, 100);
        introspect_pm_token_inner(
            &cache,
            &reqwest::Client::new(),
            &url,
            "cid",
            "secret",
            "tok-under-outage",
            false,
        )
        .await
        .expect_err("a non-2xx introspection response must surface as an error")
    }

    /// Core regression: a PM `503` introspection outage must map to a retryable
    /// `503 identity_provider_unavailable`, NOT the caller's `invalid_token`
    /// fallback. Pre-fix the non-2xx error carried no typed status, so the
    /// classifier treated it as a genuine rejection and returned the `4xx`
    /// fallback — the exact conflation that forces a valid-token client to
    /// re-login during a transient PM outage.
    #[tokio::test]
    async fn pm_503_introspection_outage_maps_to_503_not_invalid_token() {
        let err = introspect_err(StatusCode::SERVICE_UNAVAILABLE).await;
        let (status, body) =
            sso_callback_pm_call_error(err, "invalid_token", "Invalid or expired token");
        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "a transient PM 5xx introspection outage must be a retryable 503, not invalid_token",
        );
        assert_eq!(body.0.error, "identity_provider_unavailable");
    }

    /// A PM `502` gateway error is likewise a transient outage → retryable `503`.
    #[tokio::test]
    async fn pm_502_gateway_error_maps_to_503() {
        let err = introspect_err(StatusCode::BAD_GATEWAY).await;
        let (status, body) =
            sso_callback_pm_call_error(err, "invalid_token", "Invalid or expired token");
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.0.error, "identity_provider_unavailable");
    }

    /// A PM `504` gateway timeout is a transient outage → retryable `503`.
    #[tokio::test]
    async fn pm_504_gateway_timeout_maps_to_503() {
        let err = introspect_err(StatusCode::GATEWAY_TIMEOUT).await;
        let (status, _body) =
            sso_callback_pm_call_error(err, "invalid_token", "Invalid or expired token");
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    /// Contrast: a genuine PM `4xx` introspection response (e.g. a malformed
    /// request / bad client credentials — NOT a 5xx outage) stays the caller's
    /// `400` fallback, so the outage classifier never over-triggers and a real
    /// client error is still reported as such.
    #[tokio::test]
    async fn pm_4xx_introspection_rejection_stays_400() {
        let err = introspect_err(StatusCode::BAD_REQUEST).await;
        let (status, body) =
            sso_callback_pm_call_error(err, "invalid_token", "Invalid or expired token");
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "a genuine PM 4xx rejection must stay a 400, not be treated as an outage",
        );
        assert_eq!(body.0.error, "invalid_token");
    }
}

// ==================== Cookie security unit tests (P0-12) ====================

#[cfg(test)]
mod cookie_security_tests {
    use super::super::build_portal_session_cookie;
    use super::super::{build_sso_state_cookie, extract_sso_state_cookie, sso_state_matches};

    /// Return the trimmed `Path=` attribute segment (e.g. `Path=/api/v1/sso`)
    /// from a Set-Cookie header string, if present.
    fn cookie_path_attr(cookie: &str) -> Option<&str> {
        cookie
            .split(';')
            .map(str::trim)
            .find(|seg| seg.starts_with("Path="))
    }

    #[test]
    fn sso_state_cookie_is_lax_httponly_secure_and_callback_scoped() {
        let c = build_sso_state_cookie("abc", 600);
        assert!(c.starts_with("sso_state=abc;"), "{c}");
        assert!(c.contains("SameSite=Lax"), "{c}");
        assert!(c.contains("HttpOnly"), "{c}");
        assert!(c.contains("Secure"), "{c}");
        assert!(c.contains("Path=/api/v1/sso/callback;"), "{c}");
        assert!(c.contains("Max-Age=600"), "{c}");
    }

    #[test]
    fn extract_sso_state_cookie_finds_value_among_others() {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            axum::http::header::COOKIE,
            "portal_session=x; sso_state=s-123; other=y"
                .parse()
                .unwrap(),
        );
        assert_eq!(extract_sso_state_cookie(&h).as_deref(), Some("s-123"));
        assert_eq!(
            extract_sso_state_cookie(&axum::http::HeaderMap::new()),
            None
        );
    }

    #[test]
    fn extract_cookie_matches_whole_name_across_cookie_headers() {
        let mut h = axum::http::HeaderMap::new();
        h.append(
            axum::http::header::COOKIE,
            "sso_state_x=no".parse().unwrap(),
        );
        h.append(
            axum::http::header::COOKIE,
            "a=b; sso_state=yes".parse().unwrap(),
        );
        assert_eq!(extract_sso_state_cookie(&h).as_deref(), Some("yes"));
    }

    #[test]
    fn sso_state_matches_requires_exact_non_empty_match() {
        assert!(sso_state_matches("s-123", "s-123"));
        assert!(!sso_state_matches("s-124", "s-123"));
        assert!(!sso_state_matches("s-12", "s-123"));
        assert!(!sso_state_matches("", ""));
    }

    /// P0-12 / gap-security-435-cookie-scope: portal_session cookie must carry
    /// SameSite=Strict (not Lax) and be scoped to /api/v1/sso (not /).
    #[test]
    fn portal_session_cookie_samesite_is_strict() {
        let cookie = build_portal_session_cookie("my.session.token", 604800).expect("valid token");
        assert!(
            cookie.contains("SameSite=Strict"),
            "Expected SameSite=Strict, got: {cookie}"
        );
    }

    /// `HttpOnly` must always be present on the portal session cookie.
    #[test]
    fn portal_session_cookie_always_httponly() {
        let cookie = build_portal_session_cookie("tok", 3600).expect("valid");
        assert!(
            cookie.contains("HttpOnly"),
            "Missing HttpOnly flag: {cookie}"
        );
    }

    /// `Secure` must always be present on the portal session cookie.
    #[test]
    fn portal_session_cookie_always_secure() {
        let cookie = build_portal_session_cookie("tok", 3600).expect("valid");
        assert!(cookie.contains("Secure"), "Missing Secure flag: {cookie}");
    }

    /// Path must be `/api/v1/sso`, not root `/`.
    ///
    /// A root path would send the portal session cookie on every request to
    /// reality-server (listing searches, etc.) — unnecessary exposure.
    #[test]
    fn portal_session_cookie_path_scoped_to_sso() {
        let cookie = build_portal_session_cookie("tok", 3600).expect("valid");
        assert!(
            cookie.contains("Path=/api/v1/sso"),
            "Expected Path=/api/v1/sso, got: {cookie}"
        );
        assert!(
            !cookie.contains("Path=/;") && !cookie.ends_with("Path=/"),
            "Cookie path must not be root /: {cookie}"
        );
    }

    /// Clear-cookie (Max-Age=0) must still carry all security attributes.
    #[test]
    fn clear_portal_session_cookie_has_all_security_flags() {
        let cookie = build_portal_session_cookie("", 0).expect("valid");
        assert!(cookie.contains("HttpOnly"), "Missing HttpOnly: {cookie}");
        assert!(cookie.contains("Secure"), "Missing Secure: {cookie}");
        assert!(
            cookie.contains("SameSite=Strict"),
            "Missing SameSite=Strict: {cookie}"
        );
        assert!(cookie.contains("Path=/api/v1/sso"), "Wrong path: {cookie}");
        assert!(cookie.contains("Max-Age=0"), "Expected Max-Age=0: {cookie}");
    }

    /// Session tokens with injection characters must be rejected (RFC 6265 parity
    /// with the equivalent guard in api-server's `build_refresh_cookie`).
    #[test]
    fn portal_session_cookie_rejects_semicolon_injection() {
        let result = build_portal_session_cookie("valid; Expires=0", 3600);
        assert!(result.is_err(), "Should reject semicolon in session token");
    }

    // ==================== Path-reconciliation tests (#617) ====================
    //
    // Issue #617: PR #565 changed `portal_session` Path from `/` to `/api/v1/sso`.
    // These tests confirm:
    //   1. Path is exactly `/api/v1/sso` with no trailing slash (browser bug risk).
    //   2. Set-cookie and clear-cookie use the SAME Path (silent no-op logout risk).
    //   3. `extract_session_cookie` (the read-side) correctly parses `portal_session=`
    //      cookies — verifying the write path and read path are in sync.
    //   4. The SSO callback sets the cookie in the same response that redirects to
    //      the SPA — the SameSite=Strict attribute is safe here because the cookie
    //      is being SET (not read) on the callback redirect. Subsequent same-site
    //      requests from the SPA include the cookie normally.

    /// Path must be exactly `/api/v1/sso` — no trailing slash.
    ///
    /// A trailing slash causes path-mismatch on the SSO callback URL
    /// `/api/v1/sso/callback` on some browsers, silently omitting the cookie
    /// from the SSO logout and session-read requests.
    #[test]
    fn portal_session_cookie_path_has_no_trailing_slash() {
        let cookie = build_portal_session_cookie("tok", 3600).expect("valid");
        let path_attr = cookie_path_attr(&cookie).expect("Path attribute must be present");
        assert_eq!(
            path_attr, "Path=/api/v1/sso",
            "Cookie Path must be exactly /api/v1/sso (no trailing slash): {cookie}"
        );
    }

    /// Set-cookie and clear-cookie must use the SAME Path.
    ///
    /// Different paths means the browser cannot expire the live cookie via the
    /// logout clear-cookie (silent no-op logout — issue #617 core risk).
    #[test]
    fn portal_session_set_and_clear_cookie_use_identical_path() {
        let set_cookie = build_portal_session_cookie("my.session.token", 604800).expect("set");
        let clear_cookie = build_portal_session_cookie("", 0).expect("clear");

        assert_eq!(
            cookie_path_attr(&set_cookie).unwrap_or_default(),
            cookie_path_attr(&clear_cookie).unwrap_or_default(),
            "Set-cookie and clear-cookie must carry the same Path; set={set_cookie}, clear={clear_cookie}"
        );
    }

    /// `extract_session_cookie` (the read-side) correctly round-trips with
    /// `build_portal_session_cookie` (the write-side).
    ///
    /// Confirms there is no name mismatch between how the cookie is SET
    /// and how it is READ — which would silently break SSO logout / session
    /// reads after the Path scope change.
    #[test]
    fn extract_session_cookie_round_trips_with_build() {
        use crate::extractors::auth::extract_session_cookie;

        let expected_token = "test.portal.session.token";
        // Simulate a browser request that carries the cookie the server set.
        // The browser sends only `name=value` pairs — no attributes.
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            format!("portal_session={expected_token}").parse().unwrap(),
        );
        let extracted = extract_session_cookie(&headers);
        assert_eq!(
            extracted.as_deref(),
            Some(expected_token),
            "extract_session_cookie must recover the token set by build_portal_session_cookie"
        );
    }

    /// `extract_session_cookie` must not return a token when no `portal_session`
    /// cookie is present — SSO callback does NOT read the cookie; it sets it.
    #[test]
    fn extract_session_cookie_absent_returns_none_for_callback_path() {
        use crate::extractors::auth::extract_session_cookie;

        // Simulate the SSO callback request — browser has no portal_session yet.
        let headers = axum::http::HeaderMap::new();
        let result = extract_session_cookie(&headers);
        assert!(
            result.is_none(),
            "No portal_session cookie in SSO callback request — expected None: {result:?}"
        );
    }
}

// ==================== SSO consumer security tests (issue #820 / PR #921) ====================
//
// PR #921 ("fix(security): SSO consumer review findings", closes #820) confirmed
// the SSO-consumer open-redirect guard and the PM->portal role boundary as
// in-scope security properties, but only the in-memory mobile-token store fix
// shipped with regression tests. These cover the two consumer behaviors that
// the review relied on but that had no regression test:
//
//   1. `check_redirect_uri_allowed` — open-redirect prevention (P2): relative
//      paths pass, non-http(s) schemes are blocked, protocol-relative and
//      off-allowlist origins are rejected, allowlisted origins (incl. port)
//      pass.
//   2. `role_mapping` — the portal/PM boundary (P2): PM roles map only to
//      portal roles, unknown roles fall back to the least-privileged `user`,
//      and portal permissions never leak PM-tenant scopes.
#[cfg(test)]
mod sso_consumer_security_tests {
    use super::super::redirect::check_redirect_uri_allowed;
    use super::super::role_mapping::{self, portal_roles};

    fn origins() -> Vec<String> {
        vec![
            "https://portal.example.com".to_string(),
            "http://localhost:3000".to_string(),
        ]
    }

    // ---- open-redirect guard (issue #820 P2) ----

    /// Same-origin relative paths are always allowed (browser resolves them
    /// against the trusted reality-web origin).
    #[test]
    fn redirect_relative_path_is_allowed() {
        assert!(check_redirect_uri_allowed("/dashboard", &origins()).is_ok());
        assert!(check_redirect_uri_allowed("/", &origins()).is_ok());
    }

    /// An absolute URL whose origin is on the allowlist is accepted, including
    /// an explicit port.
    #[test]
    fn redirect_allowlisted_origin_is_allowed() {
        assert!(
            check_redirect_uri_allowed("https://portal.example.com/welcome", &origins()).is_ok()
        );
        assert!(check_redirect_uri_allowed("http://localhost:3000/cb", &origins()).is_ok());
    }

    /// Regression (issue #820 open-redirect): an absolute URL to an origin NOT
    /// on the allowlist must be rejected — the core open-redirect defense.
    #[test]
    fn redirect_off_allowlist_origin_is_rejected() {
        let res = check_redirect_uri_allowed("https://evil.com/phish", &origins());
        assert!(
            res.is_err(),
            "off-allowlist origin must be rejected: {res:?}"
        );
    }

    /// A scheme/host match must still require the matching port — a different
    /// port is a different origin and must be rejected.
    #[test]
    fn redirect_wrong_port_is_rejected() {
        // localhost:3000 is allowed; localhost:9999 is a different origin.
        let res = check_redirect_uri_allowed("http://localhost:9999/cb", &origins());
        assert!(
            res.is_err(),
            "different port is a different origin: {res:?}"
        );
    }

    /// Regression (issue #820): protocol-relative URLs (`//evil.com`) are not
    /// relative paths — they must fall through to allowlist matching and be
    /// rejected, not silently treated as same-origin.
    #[test]
    fn redirect_protocol_relative_is_not_treated_as_relative() {
        let res = check_redirect_uri_allowed("//evil.com/phish", &origins());
        assert!(
            res.is_err(),
            "protocol-relative URL must not bypass the allowlist: {res:?}"
        );
    }

    /// Regression (open-redirect): a backslash-obfuscated authority
    /// (`/\evil.com`, `/\\evil.com`, `/\/evil.com`) must NOT be treated as a
    /// same-origin relative path. Browsers normalise `\` to `/`, so these
    /// resolve to the foreign authority `//evil.com`. They must fall through to
    /// allowlist matching (and be rejected here, with an empty allowlist),
    /// while a legitimate relative path like `/dashboard` still passes.
    #[test]
    fn redirect_backslash_authority_is_not_treated_as_relative() {
        let empty: Vec<String> = Vec::new();
        for raw in ["/\\evil.com", "/\\\\evil.com", "/\\/evil.com"] {
            let res = check_redirect_uri_allowed(raw, &empty);
            assert!(
                res.is_err(),
                "backslash-obfuscated authority must not bypass the allowlist: {raw} -> {res:?}"
            );
        }
        // Guard against over-tightening: a legitimate relative path still works.
        assert!(check_redirect_uri_allowed("/dashboard", &empty).is_ok());
        // Existing behaviour preserved: protocol-relative form also rejected.
        assert!(check_redirect_uri_allowed("//evil.com", &empty).is_err());
    }

    /// Regression (open-redirect, backslash + stripped control char): browsers
    /// remove ASCII tab (`\t`), newline (`\n`) and carriage return (`\r`) from a
    /// URL *before* normalising `\` to `/`. A literal-prefix check that only
    /// rejects a backslash **immediately** after the leading slash therefore
    /// misses a control char smuggled between them: the server sees
    /// `/<tab>\evil.com` (second char is the tab, so neither `//` nor `/\`), but
    /// the browser strips the tab and resolves `/\evil.com` -> `//evil.com`, the
    /// foreign authority `evil.com`. All such forms must be rejected, while a
    /// legitimate relative path is still allowed.
    #[test]
    fn redirect_backslash_with_stripped_control_char_is_not_treated_as_relative() {
        let empty: Vec<String> = Vec::new();
        for raw in [
            "/\t\\evil.com",   // tab between slash and backslash
            "/\n\\evil.com",   // newline
            "/\r\\evil.com",   // carriage return
            "/\r\n\\evil.com", // CRLF
            "/\t/evil.com",    // tab then protocol-relative slash
            "\\\\evil.com",    // bare leading double backslash -> //evil.com
            "\\/evil.com",     // backslash + slash -> //evil.com
        ] {
            let res = check_redirect_uri_allowed(raw, &empty);
            assert!(
                res.is_err(),
                "backslash authority with stripped control char must not bypass the allowlist: {raw:?} -> {res:?}"
            );
        }
        // Guard against over-tightening: a plain relative path, and a relative
        // path that merely contains a (same-origin) backslash deeper in the
        // path, still pass.
        assert!(check_redirect_uri_allowed("/dashboard", &empty).is_ok());
        assert!(check_redirect_uri_allowed("/a\\b", &empty).is_ok());
    }

    /// Regression (issue #820): dangerous non-http(s) schemes (`javascript:`,
    /// `data:`, `file:`) must be blocked outright.
    #[test]
    fn redirect_dangerous_schemes_are_blocked() {
        for raw in [
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
        ] {
            let res = check_redirect_uri_allowed(raw, &origins());
            assert!(res.is_err(), "scheme must be blocked: {raw} -> {res:?}");
        }
    }

    /// With no allowlist configured, every absolute origin is rejected
    /// (fail-closed), while relative paths still work.
    #[test]
    fn redirect_empty_allowlist_rejects_absolute_allows_relative() {
        let empty: Vec<String> = Vec::new();
        assert!(check_redirect_uri_allowed("/home", &empty).is_ok());
        assert!(check_redirect_uri_allowed("https://portal.example.com/x", &empty).is_err());
    }

    // ---- PM -> portal role boundary (issue #820 P2) ----

    /// PM roles map only to portal roles (never carry PM-tenant scopes through).
    #[test]
    fn pm_roles_map_to_expected_portal_roles() {
        assert_eq!(
            role_mapping::map_pm_role_to_portal("real_estate_agent"),
            portal_roles::AGENT
        );
        assert_eq!(
            role_mapping::map_pm_role_to_portal("property_manager"),
            portal_roles::AGENT
        );
        assert_eq!(
            role_mapping::map_pm_role_to_portal("manager"),
            portal_roles::PROPERTY_OWNER
        );
        assert_eq!(
            role_mapping::map_pm_role_to_portal("owner"),
            portal_roles::PROPERTY_OWNER
        );
        assert_eq!(
            role_mapping::map_pm_role_to_portal("technical_manager"),
            portal_roles::VERIFIED_USER
        );
        assert_eq!(
            role_mapping::map_pm_role_to_portal("tenant"),
            portal_roles::USER
        );
        assert_eq!(
            role_mapping::map_pm_role_to_portal("resident"),
            portal_roles::USER
        );
    }

    /// Regression (issue #820 boundary): an unknown / unexpected PM role must
    /// fall back to the least-privileged portal role, never to an elevated one.
    #[test]
    fn unknown_pm_role_falls_back_to_least_privilege() {
        assert_eq!(
            role_mapping::map_pm_role_to_portal("super_admin"),
            portal_roles::USER
        );
        assert_eq!(role_mapping::map_pm_role_to_portal(""), portal_roles::USER);
        assert_eq!(
            role_mapping::map_pm_role_to_portal("administrator"),
            portal_roles::USER
        );
    }

    /// Only management-capable PM roles grant listing management.
    #[test]
    fn can_manage_listings_only_for_management_roles() {
        for role in ["real_estate_agent", "property_manager", "manager", "owner"] {
            assert!(
                role_mapping::can_manage_listings(role),
                "{role} should manage listings"
            );
        }
        for role in ["technical_manager", "tenant", "resident", "super_admin", ""] {
            assert!(
                !role_mapping::can_manage_listings(role),
                "{role} must NOT manage listings"
            );
        }
    }

    /// Regression (issue #820 boundary): portal permissions are scoped to portal
    /// actions only — a basic `user` gets the minimum, and no portal role leaks
    /// PM-tenant management scopes.
    #[test]
    fn portal_permissions_do_not_leak_pm_scopes() {
        // Basic user is least-privileged.
        assert_eq!(
            role_mapping::get_portal_permissions(portal_roles::USER),
            vec!["favorites:manage"]
        );
        // Unknown portal role gets nothing.
        assert!(role_mapping::get_portal_permissions("super_admin").is_empty());

        // No portal role grants anything outside the listings/inquiries/
        // analytics/favorites portal surface (e.g. tenant/org/billing scopes).
        for role in [
            portal_roles::AGENT,
            portal_roles::PROPERTY_OWNER,
            portal_roles::VERIFIED_USER,
            portal_roles::USER,
        ] {
            for perm in role_mapping::get_portal_permissions(role) {
                let prefix = perm.split(':').next().unwrap_or("");
                assert!(
                    matches!(prefix, "listings" | "inquiries" | "analytics" | "favorites"),
                    "portal role {role} leaked non-portal scope: {perm}"
                );
            }
        }
    }
}

#[cfg(test)]
mod pkce_verifier_tests {
    use super::super::{generate_code_challenge, generate_code_verifier};

    /// `generate_code_verifier` returns `Ok` with a URL-safe, base64url (no-pad)
    /// verifier under a healthy OS RNG. The function now surfaces entropy-source
    /// failures as `Err` instead of panicking the worker (OS-RNG `.expect`
    /// removal regression); this locks in the fallible contract so the happy
    /// path keeps producing a usable PKCE verifier + challenge pair.
    #[test]
    fn verifier_is_url_safe_and_derives_a_challenge() {
        let verifier = generate_code_verifier().expect("healthy OS RNG yields a verifier");
        // 32 random bytes → base64url-no-pad → 43 chars.
        assert_eq!(verifier.len(), 43, "expected a 43-char base64url verifier");
        assert!(
            verifier
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "verifier must be URL-safe base64 (no padding): {verifier}"
        );
        // The challenge derivation must accept the verifier and stay URL-safe.
        let challenge = generate_code_challenge(&verifier);
        assert_eq!(
            challenge.len(),
            43,
            "SHA-256 → base64url-no-pad is 43 chars"
        );
        assert!(
            challenge
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "challenge must be URL-safe base64 (no padding): {challenge}"
        );
    }

    /// Two successive calls must not collide — the verifier is the PKCE
    /// proof-of-possession secret and must be freshly random each login.
    #[test]
    fn successive_verifiers_differ() {
        let a = generate_code_verifier().expect("rng ok");
        let b = generate_code_verifier().expect("rng ok");
        assert_ne!(a, b, "PKCE verifiers must be unique per login");
    }
}

#[cfg(test)]
mod sso_persistence_db_error_leak_tests {
    use super::super::sso_callback_internal_error;
    use axum::http::StatusCode;

    /// Security regression (code-review finding
    /// `code-review-reality-server-raw-db-error-leak-multi`): the SSO JSON
    /// handlers that persist via DB-backed services — `validate_mobile_sso_token`,
    /// `exchange_pm_token` and `sync_session` — must map a failed user upsert or
    /// session creation to a `500` whose body carries ONLY a generic message.
    /// Before the fix each handler passed `&e.to_string()` straight into the
    /// `SsoError` body, leaking the raw `sqlx`/`anyhow` DB error (Postgres
    /// table, column and constraint names, sometimes pool/TLS state) to an
    /// unauthenticated SSO caller — exactly the class
    /// `util::errors::db_error` exists to prevent, but on the `SsoError` JSON
    /// surface. The three handlers now delegate to `sso_callback_internal_error`,
    /// which logs the detail server-side and returns the fixed generic message.
    ///
    /// Covers `session_create_failed`; the `user_create_failed` code is already
    /// locked by `sso_callback_error_sanitization_tests`.
    #[test]
    fn session_create_db_error_is_not_leaked_to_client_body() {
        // Representative anyhow-wrapped sqlx error, exactly as
        // `SessionService::create_mobile_session` wraps a driver failure.
        let raw = "Failed to create mobile session: error returned from database: \
                   insert or update on table \"portal_sessions\" violates foreign key \
                   constraint \"portal_sessions_user_id_fkey\"";

        let (status, body) =
            sso_callback_internal_error("session_create_failed", "Failed to create session", &raw);

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body.0.error, "session_create_failed");
        assert_eq!(
            body.0.error_description.as_deref(),
            Some("Failed to create session"),
        );

        // No fragment of the raw DB error may reach the client body.
        super::test_support::assert_body_omits(
            &body.0,
            &[
                "portal_sessions",
                "portal_sessions_user_id_fkey",
                "constraint",
                "foreign key",
                "error returned from database",
            ],
        );
    }

    /// Source-level regression lock mirroring the grep guard the db-error-leak
    /// plan calls for: the DB-backed persistence failures in the SSO JSON
    /// handlers must route through `sso_callback_internal_error`, never
    /// interpolate the raw error into the `SsoError` body. Fails fast if a
    /// future edit reintroduces a `SsoError::new("<persistence-code>", <raw-error>)`
    /// leak. The needles are assembled at runtime from fragments so this test's
    /// own source can never match itself.
    #[test]
    fn persistence_handlers_do_not_interpolate_raw_db_error_into_body() {
        let src = include_str!("mod.rs");
        let raw_interp = ["&e.", "to_string()"].concat();
        for code in ["user_create_failed", "session_create_failed"] {
            let needle = ["SsoError::new(\"", code, "\", ", &raw_interp].concat();
            assert!(
                !src.contains(&needle),
                "raw DB error leaked into SsoError body for `{code}` — route it \
                 through sso_callback_internal_error instead of interpolating the error"
            );
        }
    }
}

// ============ Mobile / exchange / sync PM-call error sanitization ============
//
// Security regression (code-review finding
// `code-review-reality-server-sso-mobile-error-leak`): the mobile SSO JSON
// handlers — `create_mobile_sso_token`, `exchange_pm_token` and `sync_session`
// — validate the caller's PM token by calling `introspect_pm_token` /
// `get_user_info`. On failure those helpers return an `anyhow::Error` that wraps
// the VERBATIM PM response body (see `introspect_pm_token_inner` /
// `get_user_info`, which build `anyhow!("Token introspection failed ({status}):
// {error_text}")` / `anyhow!("Failed to get user info: {error_text}")`).
//
// Before the fix each handler built `SsoError::new(code, &e.to_string())` and
// hard-coded a `401`, so an unauthenticated caller received (a) the raw upstream
// PM body / anyhow detail in `error_description`, and (b) a non-retryable `401`
// even when PM was merely *unreachable* (a transient outage that should be a
// retryable `503`). The handlers now delegate to `sso_callback_pm_call_error`,
// which logs the detail server-side and returns a `503` for a transport outage
// or a `400` with a fixed generic message for a genuine PM rejection — matching
// the OAuth callback's policy.
//
// These tests invoke the real handlers against a stubbed PM endpoint. The
// `AppState` is built with a *lazy* (never-connected) DB pool: every failure
// path under test returns before any DB access, so no live Postgres is needed
// and the suite runs under `SQLX_OFFLINE=true cargo test -p reality-server`.
#[cfg(test)]
mod mobile_sso_error_leak_tests {
    use super::super::{
        create_mobile_sso_token, exchange_pm_token, sync_session, CreateMobileSsoTokenRequest,
        ExchangeTokenRequest, SyncSessionRequest,
    };
    use crate::state::AppState;
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use axum::{extract::State, Json, Router};

    // A leaky PM response body: carries provider-internal detail that must never
    // reach an unauthenticated SSO caller.
    const LEAK: &str = "SECRET_LEAK client secret for client_id reality-portal-prod rejected by \
         issuer https://pm-oauth.internal/introspect";

    // Fragments of `LEAK` plus the two anyhow wrappers (`introspect_pm_token_inner`
    // / `get_user_info`) that must never surface in the client body. Shared across
    // this module's handler tests so the no-leak surface is spelled once.
    const PM_LEAK_NEEDLES: &[&str] = &[
        "SECRET_LEAK",
        "reality-portal-prod",
        "pm-oauth.internal",
        "Token introspection failed",
        "Failed to get user info",
    ];

    /// Spin a throwaway PM stub on 127.0.0.1 answering `/introspect` (POST) and
    /// `/userinfo` (GET) with fixed status + body, and return its base URL.
    async fn spawn_pm_stub(
        introspect: (StatusCode, &'static str),
        userinfo: (StatusCode, &'static str),
    ) -> String {
        let app = Router::new()
            .route(
                "/introspect",
                post(move || async move { (introspect.0, introspect.1) }),
            )
            .route(
                "/userinfo",
                get(move || async move { (userinfo.0, userinfo.1) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind PM stub");
        let addr = listener.local_addr().expect("stub addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    }

    /// Build an `AppState` whose PM OAuth endpoints point at `pm_base` and whose
    /// DB pool is lazy (parsed, never connected — the paths under test return
    /// before any DB access).
    fn state_with_pm(pm_base: &str) -> AppState {
        // `AppConfig::from_env` panics without secrets unless RUST_ENV=development.
        // Serialize the env touch against other env-reading tests in this binary.
        let _guard = crate::util::env_lock();
        std::env::set_var("RUST_ENV", "development");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/reality_mobile_sso_test")
            .expect("lazy pool");
        let tenant_cache = std::sync::Arc::new(api_core::middleware::TenantResolutionCache::new(
            60, 60, 1000,
        ));
        let rate_limiters = std::sync::Arc::new(api_core::middleware::TenantRateLimiterSet::new());
        let mut state =
            AppState::new(pool, tenant_cache, rate_limiters).expect("build test AppState");
        state.config.pm_introspect_url = format!("{pm_base}/introspect");
        state.config.pm_userinfo_url = format!("{pm_base}/userinfo");
        state
    }

    /// `create_mobile_sso_token`: a genuine PM introspection rejection (non-2xx
    /// with a leaky body, no transport source) must become a sanitized `400`,
    /// not a `401` echoing the PM body.
    #[tokio::test]
    async fn create_mobile_token_introspect_rejection_is_sanitized_400() {
        let pm = spawn_pm_stub(
            (StatusCode::SERVICE_UNAVAILABLE, LEAK),
            (StatusCode::OK, "{}"),
        )
        .await;
        let state = state_with_pm(&pm);

        let (status, body) = create_mobile_sso_token(
            State(state),
            Json(CreateMobileSsoTokenRequest {
                pm_access_token: "tok-introspect-reject".to_string(),
            }),
        )
        .await
        .err()
        .expect("PM introspection failure must be an Err");

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "invalid_token");
        super::test_support::assert_body_omits(&body.0, PM_LEAK_NEEDLES);
    }

    /// `create_mobile_sso_token`: a PM *outage* (nothing listening — connect
    /// refused) must become a retryable `503 identity_provider_unavailable`, not
    /// a non-retryable `401`.
    #[tokio::test]
    async fn create_mobile_token_introspect_outage_is_503() {
        // Point at a dead port so the connect is refused at transport.
        let mut state = state_with_pm("http://127.0.0.1:1");
        state.config.pm_introspect_url = "http://127.0.0.1:1/introspect".to_string();

        let (status, body) = create_mobile_sso_token(
            State(state),
            Json(CreateMobileSsoTokenRequest {
                pm_access_token: "tok-introspect-outage".to_string(),
            }),
        )
        .await
        .err()
        .expect("PM outage must be an Err");

        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.0.error, "identity_provider_unavailable");
    }

    /// `create_mobile_sso_token`: a PM *userinfo* rejection (introspection OK,
    /// userinfo non-2xx with a leaky body) must become a sanitized `400`.
    #[tokio::test]
    async fn create_mobile_token_userinfo_rejection_is_sanitized_400() {
        let pm = spawn_pm_stub(
            (StatusCode::OK, r#"{"active":true,"sub":"u-1"}"#),
            (StatusCode::SERVICE_UNAVAILABLE, LEAK),
        )
        .await;
        let state = state_with_pm(&pm);

        let (status, body) = create_mobile_sso_token(
            State(state),
            Json(CreateMobileSsoTokenRequest {
                pm_access_token: "tok-userinfo-reject".to_string(),
            }),
        )
        .await
        .err()
        .expect("PM userinfo failure must be an Err");

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "user_info_failed");
        super::test_support::assert_body_omits(&body.0, PM_LEAK_NEEDLES);
    }

    /// `exchange_pm_token`: a genuine PM introspection rejection must become a
    /// sanitized `400`, not a `401` echoing the PM body.
    #[tokio::test]
    async fn exchange_introspect_rejection_is_sanitized_400() {
        let pm = spawn_pm_stub(
            (StatusCode::SERVICE_UNAVAILABLE, LEAK),
            (StatusCode::OK, "{}"),
        )
        .await;
        let state = state_with_pm(&pm);

        let (status, body) = exchange_pm_token(
            State(state),
            Json(ExchangeTokenRequest {
                pm_access_token: "tok-exchange-reject".to_string(),
                roles: None,
            }),
        )
        .await
        .err()
        .expect("PM introspection failure must be an Err");

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "invalid_token");
        super::test_support::assert_body_omits(&body.0, PM_LEAK_NEEDLES);
    }

    /// `sync_session`: a genuine PM introspection rejection must become a
    /// sanitized `400`, not a `401` echoing the PM body.
    #[tokio::test]
    async fn sync_session_introspect_rejection_is_sanitized_400() {
        let pm = spawn_pm_stub(
            (StatusCode::SERVICE_UNAVAILABLE, LEAK),
            (StatusCode::OK, "{}"),
        )
        .await;
        let state = state_with_pm(&pm);

        let (status, body) = sync_session(
            State(state),
            Json(SyncSessionRequest {
                pm_token: "tok-sync-reject".to_string(),
                portal_session: None,
            }),
        )
        .await
        .err()
        .expect("PM introspection failure must be an Err");

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "pm_session_invalid");
        super::test_support::assert_body_omits(&body.0, PM_LEAK_NEEDLES);
    }

    /// Source-level regression lock: the four mobile/exchange/sync handlers must
    /// not reintroduce a `SsoError::new("<pm-call-code>", &e.to_string())` leak.
    /// Needles are assembled from fragments so this test's own source can never
    /// match itself.
    #[test]
    fn mobile_handlers_do_not_interpolate_raw_pm_error_into_body() {
        let src = include_str!("mod.rs");
        let raw_interp = ["&e.", "to_string()"].concat();
        for code in ["invalid_token", "user_info_failed", "pm_session_invalid"] {
            let needle = ["SsoError::new(\"", code, "\", ", &raw_interp].concat();
            assert!(
                !src.contains(&needle),
                "raw PM-call error leaked into SsoError body for `{code}` — route it \
                 through sso_callback_pm_call_error instead of interpolating the error"
            );
        }
    }
}

// ============ Pending-SSO-state durability / graceful-degradation ============
//
// Correctness guard for code-review finding
// `code-review-reality-server-sso-pending-state-in-memory`: the pending PKCE
// login store (`AppState::sso_sessions`) is an in-process `Mutex<HashMap>`, so
// it is lost on a reality-server restart and not shared across instances. The
// finding's concern is that this "breaks the SSO callback in a multi-instance
// or post-restart scenario".
//
// A full migration to a shared/durable store is a deliberately-deferred
// follow-up (reality-server has no Redis dependency, and a Postgres-backed
// pending-session table is a schema/migration change) — identical to the
// accepted deferral already documented on the sibling `SsoTokenService`
// mobile-token store (issue #820). What matters for correctness until then is
// that the loss degrades *gracefully*: a callback that arrives from the
// browser that started the flow (so its `sso_state` cookie matches `state`) but
// whose server-side pending session is gone must return a clean, retryable
// `400 invalid_state` — NOT a panic, a `500`, or any DB access. These tests
// lock that contract so a future refactor cannot turn the pending-state-loss
// path into a hard failure.
//
// The handler returns on the pending-session lookup miss *before* any PM or DB
// call, so the `AppState` is built with a lazy (never-connected) DB pool and
// the suite runs under `SQLX_OFFLINE=true cargo test -p reality-server`.
#[cfg(test)]
mod sso_pending_state_tests {
    use super::super::{sso_callback, SsoCallbackQuery};
    use crate::state::AppState;
    use axum::extract::{Query, State};
    use axum::http::{header, HeaderMap, StatusCode};

    /// Build an `AppState` with an empty pending-SSO store (the post-restart /
    /// wrong-instance condition) and a lazy, never-connected DB pool. The paths
    /// under test return before any DB or PM access, so no live Postgres is
    /// needed.
    fn fresh_state() -> AppState {
        // `AppConfig::from_env` panics without secrets unless RUST_ENV=development.
        // Serialize the env touch against other env-reading tests in this binary.
        let _guard = crate::util::env_lock();
        std::env::set_var("RUST_ENV", "development");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/reality_pending_sso_test")
            .expect("lazy pool");
        let tenant_cache = std::sync::Arc::new(api_core::middleware::TenantResolutionCache::new(
            60, 60, 1000,
        ));
        let rate_limiters = std::sync::Arc::new(api_core::middleware::TenantRateLimiterSet::new());
        AppState::new(pool, tenant_cache, rate_limiters).expect("build test AppState")
    }

    /// Build the callback request headers carrying the one-shot `sso_state`
    /// browser-binding cookie set by `sso_login`, so the login-CSRF check
    /// passes and the handler proceeds to the (empty) pending-session lookup —
    /// exactly what a legitimate browser does after a server restart, since the
    /// cookie survives the restart even though the server-side state does not.
    fn headers_with_sso_state_cookie(state_value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            format!("sso_state={state_value}")
                .parse()
                .expect("valid cookie header"),
        );
        headers
    }

    /// Core regression: the browser that started the flow completes the callback
    /// (its `sso_state` cookie matches `state`) but the in-memory pending
    /// session is gone (server restarted, or the callback hit a different
    /// instance). The handler must degrade to a clean, retryable
    /// `400 invalid_state`, never a panic or a `500`.
    #[tokio::test]
    async fn callback_with_lost_pending_session_degrades_to_invalid_state_400() {
        let state_value = "pending-lost-after-restart-123";
        let st = fresh_state();

        // Precondition: post-restart the pending store is empty.
        assert!(
            st.sso_sessions.lock().await.is_empty(),
            "a freshly-started instance holds no pending SSO sessions"
        );

        let (status, body) = sso_callback(
            State(st),
            headers_with_sso_state_cookie(state_value),
            Query(SsoCallbackQuery {
                code: Some("auth-code-from-pm".to_string()),
                state: Some(state_value.to_string()),
                error: None,
                error_description: None,
            }),
        )
        .await
        .err()
        .expect("a callback whose pending session was lost must be an Err, not a success");

        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "pending-state loss must be a clean, retryable client 400 — not a 500/panic",
        );
        assert_eq!(
            body.0.error, "invalid_state",
            "the client sees the generic invalid_state code (cause not disclosed)",
        );
    }

    /// A callback whose `sso_state` cookie does NOT match `state` is rejected at
    /// the login-CSRF check, before the pending-session lookup — also a clean
    /// `400 invalid_state`. This pins that the cookie binding is enforced and
    /// that a forged callback and a lost-state callback are indistinguishable to
    /// the client (no cause disclosure).
    #[tokio::test]
    async fn callback_with_mismatched_state_cookie_is_invalid_state_400() {
        let st = fresh_state();

        let (status, body) = sso_callback(
            State(st),
            headers_with_sso_state_cookie("cookie-value"),
            Query(SsoCallbackQuery {
                code: Some("auth-code".to_string()),
                state: Some("different-state-value".to_string()),
                error: None,
                error_description: None,
            }),
        )
        .await
        .err()
        .expect("a state/cookie mismatch must be an Err");

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0.error, "invalid_state");
    }

    /// SECURITY regression (code-review finding
    /// `code-review-reality-server-sso-error-leak`): when PM returns an OAuth
    /// error on the callback redirect (`?error=...&error_description=...`), the
    /// handler must NOT reflect the upstream `error` / `error_description` into
    /// the client body — both are upstream-/attacker-controlled free text on the
    /// callback URL and can carry provider-internal detail (issuer/endpoint/
    /// client-config hints). The client must see only the fixed, generic
    /// `sso_authorization_failed` code and a canned message; the raw upstream
    /// detail is logged server-side. This branch runs before any PM/DB call, so
    /// the lazy-pool `fresh_state()` and an empty header map suffice.
    #[tokio::test]
    async fn callback_with_upstream_oauth_error_does_not_leak_provider_detail() {
        let st = fresh_state();

        // Upstream-controlled detail that must never reach the client body.
        let leaky_description =
            "client secret for client_id acme-prod is invalid at https://pm.internal/oauth/token";

        let (status, body) = sso_callback(
            State(st),
            HeaderMap::new(),
            Query(SsoCallbackQuery {
                code: None,
                state: None,
                error: Some("invalid_client".to_string()),
                error_description: Some(leaky_description.to_string()),
            }),
        )
        .await
        .err()
        .expect("an upstream OAuth error must be an Err, not a success");

        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "an upstream OAuth rejection is a client-facing 400",
        );
        assert_eq!(
            body.0.error, "sso_authorization_failed",
            "the client sees only the generic code, never the upstream OAuth error code",
        );
        let description = body.0.error_description.unwrap_or_default();
        assert!(
            !description.contains("client secret")
                && !description.contains("pm.internal")
                && !description.contains("acme-prod"),
            "upstream error_description leaked verbatim into the client body: {description:?}",
        );
    }
}

// ============ sync_session backend-outage fail-safe (no dup session) ========
//
// Correctness regression (code-review finding
// `code-review-reality-server-sync-backend-err-dupe-session`): `sync_session`
// refreshes an existing portal session via `session_service.refresh_session`,
// which returns `SessionLookupError::NotFound` for a genuinely expired/missing
// session but `SessionLookupError::Backend` for a transient DB/infrastructure
// outage (the session's validity is then UNKNOWN).
//
// Before the fix the handler matched `Err(_)` — collapsing BOTH variants — and
// fell through to the "session invalid, create a new one" mint path. So on a
// transient DB outage it minted a DUPLICATE live session for a session that may
// well still be valid. The #4125 "backend-outage-not-401" hardening fixed this
// exact confusion for `get_session` / `refresh_session` (via
// `session_lookup_status`, which maps `Backend` to a retryable 500) but was
// never mirrored onto the `sync_session` refresh branch. The handler now splits
// the arm: a `Backend` error fails safe with a retryable `500`
// `session_refresh_failed` (never minting), while only `NotFound` mints.
//
// The test drives the real handler against a stubbed PM endpoint (active token +
// valid userinfo so the flow reaches the refresh branch) with a *lazy*,
// never-reachable DB pool. `refresh_session` is therefore the first DB touch and
// fails with `SessionLookupError::Backend` — the transient-outage scenario —
// whether Postgres is absent (connect refused) or present without the throwaway
// database (db-does-not-exist). Runs under
// `SQLX_OFFLINE=true cargo test -p reality-server`.
#[cfg(test)]
mod sync_session_backend_outage_tests {
    use super::super::{sync_session, SyncSessionRequest};
    use crate::state::AppState;
    use axum::extract::State;
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use axum::{Json, Router};

    const ACTIVE_INTROSPECT: &str = r#"{"active":true,"sub":"u-sync-1"}"#;
    const VALID_USERINFO: &str =
        r#"{"user_id":"u-sync-1","email":"sync@example.com","name":"Sync User"}"#;

    /// Spin a throwaway PM stub answering `/introspect` (POST) and `/userinfo`
    /// (GET) with fixed status + body, and return its base URL.
    async fn spawn_pm_stub(
        introspect: (StatusCode, &'static str),
        userinfo: (StatusCode, &'static str),
    ) -> String {
        let app = Router::new()
            .route(
                "/introspect",
                post(move || async move { (introspect.0, introspect.1) }),
            )
            .route(
                "/userinfo",
                get(move || async move { (userinfo.0, userinfo.1) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind PM stub");
        let addr = listener.local_addr().expect("stub addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    }

    /// Build an `AppState` whose PM OAuth endpoints point at `pm_base` and whose
    /// DB pool is lazy (parsed, never connected). Unlike the sibling leak tests,
    /// this path INTENDS to reach the DB (the portal-session refresh) and have it
    /// fail with a `Backend` error — the transient-outage condition under test.
    fn state_with_pm(pm_base: &str) -> AppState {
        // `AppConfig::from_env` panics without secrets unless RUST_ENV=development.
        // Serialize the env touch against other env-reading tests in this binary.
        let _guard = crate::util::env_lock();
        std::env::set_var("RUST_ENV", "development");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/reality_sync_outage_test")
            .expect("lazy pool");
        let tenant_cache = std::sync::Arc::new(api_core::middleware::TenantResolutionCache::new(
            60, 60, 1000,
        ));
        let rate_limiters = std::sync::Arc::new(api_core::middleware::TenantRateLimiterSet::new());
        let mut state =
            AppState::new(pool, tenant_cache, rate_limiters).expect("build test AppState");
        state.config.pm_introspect_url = format!("{pm_base}/introspect");
        state.config.pm_userinfo_url = format!("{pm_base}/userinfo");
        state
    }

    /// Core regression: a valid, active PM token plus an existing
    /// `portal_session`, but a transient DB outage when refreshing that portal
    /// session. The handler MUST fail safe with a retryable `500`
    /// `session_refresh_failed` and MUST NOT fall through to minting a fresh
    /// session (which would leave a duplicate live session behind).
    #[tokio::test]
    async fn sync_session_db_outage_on_refresh_does_not_mint_duplicate_session() {
        let pm = spawn_pm_stub(
            (StatusCode::OK, ACTIVE_INTROSPECT),
            (StatusCode::OK, VALID_USERINFO),
        )
        .await;
        let state = state_with_pm(&pm);

        let (status, body) = sync_session(
            State(state),
            Json(SyncSessionRequest {
                pm_token: "tok-sync-active".to_string(),
                portal_session: Some("existing-portal-session-token".to_string()),
            }),
        )
        .await
        .err()
        .expect(
            "a backend/DB outage while refreshing the portal session must be an Err — \
             not a freshly-minted (duplicate) session",
        );

        assert_eq!(
            status,
            StatusCode::INTERNAL_SERVER_ERROR,
            "a transient backend outage is a retryable 500, never a success that \
             duplicates the session",
        );
        assert_eq!(
            body.0.error, "session_refresh_failed",
            "the Backend error must fail safe at the refresh step",
        );
        // The pre-fix handler collapsed `Backend` into the catch-all mint arm and
        // reached the user upsert (observable as `user_create_failed` on the lazy
        // pool). Asserting we never see that code pins that the mint path is NOT
        // entered on a backend outage.
        assert_ne!(
            body.0.error, "user_create_failed",
            "sync_session must NOT enter the new-session mint path on a backend outage",
        );
    }
}

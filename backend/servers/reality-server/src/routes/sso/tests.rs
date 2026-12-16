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

// ============ Pending-session prune tests ============

#[cfg(test)]
mod pending_session_prune_tests {
    use super::super::{
        prune_expired_sso_sessions, PendingSsoSession, PENDING_SSO_SESSION_TTL_MINUTES,
    };
    use std::collections::HashMap;

    fn session(created_at: chrono::DateTime<chrono::Utc>) -> PendingSsoSession {
        PendingSsoSession {
            code_verifier: "verifier".to_string(),
            redirect_uri: None,
            created_at,
            ip_bucket: uuid::Uuid::nil(),
        }
    }

    /// Abandoned sessions older than the TTL are dropped while still-live ones
    /// are kept — the core bound on unbounded in-memory growth.
    #[test]
    fn prunes_expired_keeps_live() {
        let now = chrono::Utc::now();
        let mut sessions = HashMap::new();
        sessions.insert(
            "fresh".to_string(),
            session(now - chrono::Duration::minutes(1)),
        );
        sessions.insert(
            "stale".to_string(),
            session(now - chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES + 5)),
        );

        prune_expired_sso_sessions(&mut sessions, now);

        assert!(sessions.contains_key("fresh"), "live session must survive");
        assert!(
            !sessions.contains_key("stale"),
            "abandoned session past the TTL must be pruned"
        );
    }

    /// A session exactly at the TTL boundary is retained (`<=`), matching the
    /// callback's own `> TTL` expiry check so a session is never pruned while
    /// the callback would still accept it; one second past is pruned.
    #[test]
    fn boundary_is_inclusive() {
        let now = chrono::Utc::now();
        let mut sessions = HashMap::new();
        sessions.insert(
            "at_ttl".to_string(),
            session(now - chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES)),
        );
        sessions.insert(
            "just_past".to_string(),
            session(
                now - chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES)
                    - chrono::Duration::seconds(1),
            ),
        );

        prune_expired_sso_sessions(&mut sessions, now);

        assert!(
            sessions.contains_key("at_ttl"),
            "a session exactly at the TTL must still be redeemable"
        );
        assert!(
            !sessions.contains_key("just_past"),
            "a session one second past the TTL must be pruned"
        );
    }

    /// Pruning an empty map is a no-op (no panic, stays empty).
    #[test]
    fn empty_map_is_noop() {
        let mut sessions: HashMap<String, PendingSsoSession> = HashMap::new();
        prune_expired_sso_sessions(&mut sessions, chrono::Utc::now());
        assert!(sessions.is_empty());
    }
}

// ============ Pending-session capacity-cap tests ============

#[cfg(test)]
mod pending_session_capacity_tests {
    use super::super::{enforce_pending_sso_session_capacity, PendingSsoSession};
    use std::collections::HashMap;

    /// Build a session created `age_secs` seconds before `base` so tests can
    /// order entries by age deterministically.
    fn session_at(base: chrono::DateTime<chrono::Utc>, age_secs: i64) -> PendingSsoSession {
        PendingSsoSession {
            code_verifier: "verifier".to_string(),
            redirect_uri: None,
            created_at: base - chrono::Duration::seconds(age_secs),
            ip_bucket: uuid::Uuid::nil(),
        }
    }

    /// Below the cap, the capacity enforcement is a no-op — every live session
    /// is kept (the TTL sweep is the only thing that removes entries here).
    #[test]
    fn under_capacity_keeps_all() {
        let now = chrono::Utc::now();
        let mut sessions = HashMap::new();
        for i in 0..2 {
            sessions.insert(format!("s{i}"), session_at(now, i));
        }

        enforce_pending_sso_session_capacity(&mut sessions, 5);

        assert_eq!(sessions.len(), 2, "below the cap nothing is evicted");
    }

    /// The core bound: a flood of *still-live* sessions (none TTL-expired) must
    /// not grow the map past the cap. When the map is at the cap, enforcing it
    /// leaves room for one more insert (reduces to `max - 1`) by evicting the
    /// OLDEST entries, so the post-insert size can never exceed `max`.
    #[test]
    fn at_capacity_evicts_oldest_to_make_room() {
        let now = chrono::Utc::now();
        let mut sessions = HashMap::new();
        // 5 live sessions, distinct ages: s0 newest … s4 oldest.
        for i in 0..5 {
            sessions.insert(format!("s{i}"), session_at(now, i));
        }

        enforce_pending_sso_session_capacity(&mut sessions, 5);

        // Reduced to max - 1 = 4 so the caller's next insert lands at <= max.
        assert_eq!(sessions.len(), 4, "at the cap, make room for one insert");
        // The single oldest (s4) must be the one evicted; the 4 newest survive.
        assert!(
            !sessions.contains_key("s4"),
            "oldest session is evicted first"
        );
        for i in 0..4 {
            assert!(
                sessions.contains_key(&format!("s{i}")),
                "newer session s{i} must survive capacity eviction"
            );
        }
    }

    /// Over the cap (e.g. a cap lowered at runtime, or many inserts raced the
    /// lock) the oldest entries are evicted until `max - 1` remain.
    #[test]
    fn over_capacity_trims_to_room_for_one() {
        let now = chrono::Utc::now();
        let mut sessions = HashMap::new();
        for i in 0..10 {
            sessions.insert(format!("s{i}"), session_at(now, i));
        }

        enforce_pending_sso_session_capacity(&mut sessions, 4);

        assert_eq!(sessions.len(), 3, "trimmed to max - 1");
        // The 3 newest (smallest age) survive: s0, s1, s2.
        for i in 0..3 {
            assert!(sessions.contains_key(&format!("s{i}")));
        }
        for i in 3..10 {
            assert!(!sessions.contains_key(&format!("s{i}")));
        }
    }

    /// Regression (issue #3738): at a realistic cap, hitting capacity must trim
    /// a *batch* down to a low-water mark (`max - max/8`), not a single entry.
    ///
    /// The old implementation evicted down to exactly `max - 1`, so once the map
    /// sat at the cap *every* subsequent mint re-ran a full O(n·log n) sort +
    /// all-keys clone under the lock — the pathological case during a `/login`
    /// flood. Trimming a batch means the expensive scan runs only once per
    /// ~`max/8` inserts (the cheap `len <= target` early-return handles the rest),
    /// giving amortized O(1) per mint. This test pins the batch (>1) eviction so
    /// the per-mint regression can't silently return.
    #[test]
    fn at_capacity_trims_a_batch_for_amortization() {
        let now = chrono::Utc::now();
        let max = 64usize;
        let mut sessions = HashMap::new();
        // Fill exactly to the cap with distinct ages: s0 newest … s63 oldest.
        for i in 0..max {
            sessions.insert(format!("s{i}"), session_at(now, i as i64));
        }

        enforce_pending_sso_session_capacity(&mut sessions, max);

        // batch = max/8 = 8 → low_water = (max - 1) - (batch - 1) = max - batch.
        let batch = max / 8;
        let low_water = max - batch;
        assert_eq!(
            sessions.len(),
            low_water,
            "hitting the cap trims a batch down to the low-water mark, not one entry"
        );
        assert!(
            batch > 1,
            "the batch must be >1 so a later mint can insert without re-scanning"
        );
        // The `batch` oldest (largest age) are the ones evicted; the rest survive.
        for i in 0..low_water {
            assert!(
                sessions.contains_key(&format!("s{i}")),
                "newer session s{i} must survive the batch trim"
            );
        }
        for i in low_water..max {
            assert!(
                !sessions.contains_key(&format!("s{i}")),
                "oldest session s{i} must be evicted in the batch"
            );
        }
    }

    /// A zero cap clears the map (defensive — no entry may be held).
    #[test]
    fn zero_cap_clears() {
        let now = chrono::Utc::now();
        let mut sessions = HashMap::new();
        sessions.insert("s0".to_string(), session_at(now, 0));
        enforce_pending_sso_session_capacity(&mut sessions, 0);
        assert!(sessions.is_empty());
    }
}

// ============ Pending-session per-IP cap tests ============

#[cfg(test)]
mod pending_session_per_ip_tests {
    use super::super::{enforce_pending_sso_session_per_ip_cap, PendingSsoSession};
    use std::collections::HashMap;
    use uuid::Uuid;

    /// A pending session for `ip_bucket`, created `age_secs` before `base` so
    /// tests can order a bucket's entries by age deterministically.
    fn session_for(
        base: chrono::DateTime<chrono::Utc>,
        age_secs: i64,
        ip_bucket: Uuid,
    ) -> PendingSsoSession {
        PendingSsoSession {
            code_verifier: "verifier".to_string(),
            redirect_uri: None,
            created_at: base - chrono::Duration::seconds(age_secs),
            ip_bucket,
        }
    }

    /// Below the per-IP cap nothing is evicted — the enforcement is a no-op.
    #[test]
    fn under_cap_keeps_all() {
        let now = chrono::Utc::now();
        let attacker = Uuid::from_u128(1);
        let mut sessions = HashMap::new();
        for i in 0..2 {
            sessions.insert(format!("a{i}"), session_for(now, i, attacker));
        }

        enforce_pending_sso_session_per_ip_cap(&mut sessions, attacker, 5);

        assert_eq!(sessions.len(), 2, "below the per-IP cap nothing is evicted");
    }

    /// The core guard: a single source flooding `/login` is bounded to its own
    /// `max_per_ip - 1` slots, and the eviction removes ONLY that bucket's
    /// oldest sessions — never a different client's legitimate in-flight session.
    ///
    /// Regression for the login-availability DoS: the global cap evicts the
    /// globally-oldest entry regardless of origin, so without a per-IP cap an
    /// attacker's flood could evict a victim's pending session and break its
    /// callback. Here the victim's (older) session MUST survive while the
    /// attacker's bucket is trimmed.
    #[test]
    fn floods_own_bucket_without_evicting_other_clients() {
        let now = chrono::Utc::now();
        let attacker = Uuid::from_u128(0xA);
        let victim = Uuid::from_u128(0xB);
        let mut sessions = HashMap::new();

        // The victim's legitimate session is OLDER than the attacker's flood,
        // so a naive global oldest-first eviction would drop it first.
        sessions.insert("victim".to_string(), session_for(now, 120, victim));
        // Attacker hammers /login: 6 live sessions in one bucket, newer than the
        // victim's. a0 newest … a5 oldest (but all newer than `victim`).
        for i in 0..6 {
            sessions.insert(format!("a{i}"), session_for(now, i, attacker));
        }

        // Cap the attacker's bucket at 4 (room for the 7th insert).
        enforce_pending_sso_session_per_ip_cap(&mut sessions, attacker, 4);

        // The victim's session — a different bucket — is untouched.
        assert!(
            sessions.contains_key("victim"),
            "a flood in another bucket must never evict the victim's session"
        );
        // The attacker's bucket is trimmed to max_per_ip - 1 = 3.
        let attacker_remaining = sessions
            .values()
            .filter(|s| s.ip_bucket == attacker)
            .count();
        assert_eq!(
            attacker_remaining, 3,
            "the flooding bucket is capped to max_per_ip - 1"
        );
        // ...and it is the attacker's OLDEST that were evicted (a0..a2 survive).
        for i in 0..3 {
            assert!(
                sessions.contains_key(&format!("a{i}")),
                "the flooding bucket's newest entries survive"
            );
        }
        for i in 3..6 {
            assert!(
                !sessions.contains_key(&format!("a{i}")),
                "the flooding bucket's oldest entries are evicted"
            );
        }
    }

    /// Only the targeted bucket is scanned/evicted even when several buckets sit
    /// over the cap: enforcing for one bucket leaves the others at their current
    /// size.
    #[test]
    fn evicts_only_the_targeted_bucket() {
        let now = chrono::Utc::now();
        let bucket_a = Uuid::from_u128(0xA);
        let bucket_b = Uuid::from_u128(0xB);
        let mut sessions = HashMap::new();
        for i in 0..5 {
            sessions.insert(format!("a{i}"), session_for(now, i, bucket_a));
            sessions.insert(format!("b{i}"), session_for(now, i, bucket_b));
        }

        enforce_pending_sso_session_per_ip_cap(&mut sessions, bucket_a, 3);

        assert_eq!(
            sessions
                .values()
                .filter(|s| s.ip_bucket == bucket_a)
                .count(),
            2,
            "targeted bucket trimmed to max_per_ip - 1"
        );
        assert_eq!(
            sessions
                .values()
                .filter(|s| s.ip_bucket == bucket_b)
                .count(),
            5,
            "an untargeted bucket is left entirely alone"
        );
    }

    /// A zero per-IP cap drops every session for that bucket (defensive) while
    /// leaving other buckets intact.
    #[test]
    fn zero_cap_clears_only_that_bucket() {
        let now = chrono::Utc::now();
        let bucket_a = Uuid::from_u128(0xA);
        let bucket_b = Uuid::from_u128(0xB);
        let mut sessions = HashMap::new();
        sessions.insert("a0".to_string(), session_for(now, 0, bucket_a));
        sessions.insert("b0".to_string(), session_for(now, 0, bucket_b));

        enforce_pending_sso_session_per_ip_cap(&mut sessions, bucket_a, 0);

        assert!(!sessions.contains_key("a0"), "zero cap clears the bucket");
        assert!(sessions.contains_key("b0"), "other buckets are untouched");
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
    use super::super::{sso_callback_internal_error, sso_callback_sanitized_error};
    use axum::http::StatusCode;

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
    use super::super::introspect_pm_token_inner;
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
        )
        .await
        .expect("2xx introspection must succeed");
        assert!(result.active);

        let cached = cache.get(token).await.expect("active result is cached");
        assert!(cached.active);
        assert_eq!(cached.sub.as_deref(), Some("u-1"));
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
    use super::super::check_redirect_uri_allowed;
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

    fn assert_no_leak(serialized: &str) {
        for needle in [
            "SECRET_LEAK",
            "reality-portal-prod",
            "pm-oauth.internal",
            "Token introspection failed",
            "Failed to get user info",
        ] {
            assert!(
                !serialized.contains(needle),
                "raw upstream PM error detail `{needle}` leaked into client body: {serialized}"
            );
        }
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
        assert_no_leak(&serde_json::to_string(&body.0).expect("serialize SsoError"));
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
        assert_no_leak(&serde_json::to_string(&body.0).expect("serialize SsoError"));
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
        assert_no_leak(&serde_json::to_string(&body.0).expect("serialize SsoError"));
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
        assert_no_leak(&serde_json::to_string(&body.0).expect("serialize SsoError"));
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

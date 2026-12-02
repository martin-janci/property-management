//! SSO routes for Reality Portal (Epic 10A-SSO).
//!
//! Implements OIDC consumer flow to authenticate users via Property Management OAuth provider.
//! Supports both web-based authorization code flow and mobile deep-link token flow.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::extractors::auth::{extract_cookie, extract_session_cookie, extract_session_token};
use crate::state::AppState;
use subtle::ConstantTimeEq;

/// Maximum lifetime of a pending PKCE SSO login session, in minutes.
///
/// `sso_login` stores server-side PKCE state under a random session id; the
/// matching `sso_callback` must arrive within this window or the session is
/// rejected as expired. Kept as a single constant so the callback's expiry
/// check and the opportunistic prune in `sso_login` (see
/// [`prune_expired_sso_sessions`]) can never drift apart.
const PENDING_SSO_SESSION_TTL_MINUTES: i64 = 10;

/// Hard cap on the number of pending PKCE SSO login sessions held in memory.
///
/// The TTL sweep in [`prune_expired_sso_sessions`] bounds the map to sessions
/// created within the TTL window, but a burst of `/login` requests *within*
/// that window are all still "live" and so survive the sweep — the map could
/// still grow to one entry per request across a full TTL window (an attacker
/// hammering `/login` is a memory-DoS vector). This cap closes that gap: once
/// the map is full, minting a new session first evicts the oldest entries (see
/// [`enforce_pending_sso_session_capacity`]) so the map can never exceed this
/// many entries regardless of request rate. Mirrors the bounded per-IP
/// rate-limiter maps (`INQUIRY_RATE_LIMIT_MAX_IPS`) already used in this
/// server. ~50k `PendingSsoSession` entries is only a few MB, well above any
/// legitimate concurrent-login volume.
const MAX_PENDING_SSO_SESSIONS: usize = 50_000;

/// Create SSO router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Web SSO flow
        .route("/login", get(sso_login))
        .route("/callback", get(sso_callback))
        .route("/logout", post(sso_logout))
        // Mobile deep-link SSO
        .route("/mobile/token", post(create_mobile_sso_token))
        .route("/mobile/validate", post(validate_mobile_sso_token))
        // Session management
        .route("/session", get(get_session))
        .route("/refresh", post(refresh_session))
        // Story 96.3: SSO Token Exchange & Session Sync
        .route("/exchange", post(exchange_pm_token))
        .route("/sync", post(sync_session))
        .route("/roles", get(get_mapped_roles))
}

// ==================== Web SSO Flow ====================

/// SSO login query parameters.
///
/// SECURITY (H1, round-9 audit): the `state` parameter is intentionally
/// absent. CSRF protection uses the server-generated PKCE session id (stored
/// server-side, threaded through the OAuth `state` query param to the
/// authorization endpoint) **bound to the initiating browser** via the
/// short-lived `sso_state` cookie set by `sso_login`; `sso_callback` requires
/// that cookie to match `state` (a server-side id alone would not stop login
/// CSRF — anyone holding a fresh code+state URL could complete it in another
/// browser). A user-supplied
/// `state` value was previously accepted, stored, and silently dropped —
/// which advertised a CSRF surface that did not actually exist. If a future
/// client needs round-trip state, add it as a separate `client_state` cookie
/// or set via POST instead of leaking it into the redirect chain.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SsoLoginQuery {
    /// Where to redirect after successful login. MUST resolve to an origin
    /// in `ALLOWED_REDIRECT_ORIGINS`; anything else is rejected with 400.
    pub redirect_uri: Option<String>,
}

/// Initiate SSO login - redirects to PM OAuth provider.
#[utoipa::path(
    get,
    path = "/api/v1/sso/login",
    tag = "SSO",
    params(
        ("redirect_uri" = Option<String>, Query, description = "Post-login redirect URI (must match ALLOWED_REDIRECT_ORIGINS)")
    ),
    responses(
        (status = 302, description = "Redirect to PM OAuth authorize endpoint"),
        (status = 400, description = "redirect_uri rejected by allowlist", body = SsoError)
    )
)]
pub async fn sso_login(
    State(state): State<AppState>,
    Query(params): Query<SsoLoginQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // SECURITY (H1, round-9 audit): validate redirect_uri against allowlist
    // BEFORE storing it. Without this, /api/v1/sso/login?redirect_uri=https://evil.com
    // would persist an attacker-controlled URL to be served by the callback.
    if let Some(uri) = params.redirect_uri.as_deref() {
        if let Err(err) = ensure_redirect_uri_allowed(&state, uri) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(SsoError::new("invalid_redirect_uri", &err)),
            ));
        }
    }

    // Generate PKCE code verifier and challenge. A failure of the OS entropy
    // source must not panic the worker — degrade to 503 so the client can retry.
    let code_verifier = match generate_code_verifier() {
        Ok(v) => v,
        Err(err) => {
            tracing::error!(error = %err, "Failed to generate PKCE code verifier");
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(SsoError::new(
                    "rng_unavailable",
                    "Login is temporarily unavailable. Please try again.",
                )),
            ));
        }
    };
    let code_challenge = generate_code_challenge(&code_verifier);

    // Store code verifier in session (to be retrieved in callback)
    let session_id = uuid::Uuid::new_v4().to_string();

    // Store session data for callback. Opportunistically prune abandoned
    // pending sessions first (under the lock we already hold) so the in-memory
    // map stays bounded to the TTL window instead of growing unbounded with
    // never-completed logins — see prune_expired_sso_sessions.
    let mut sessions = state.sso_sessions.lock().await;
    prune_expired_sso_sessions(&mut sessions, chrono::Utc::now());
    // Capacity cap (defense in depth over the TTL sweep): a flood of /login
    // requests within the TTL window are all still live, so the sweep above
    // evicts none of them. Enforce a hard cap so such a burst can never grow
    // the map without bound — the oldest pending sessions are evicted to make
    // room for this insert.
    enforce_pending_sso_session_capacity(&mut sessions, MAX_PENDING_SSO_SESSIONS);
    sessions.insert(
        session_id.clone(),
        PendingSsoSession {
            code_verifier,
            redirect_uri: params.redirect_uri.clone(),
            created_at: chrono::Utc::now(),
        },
    );
    drop(sessions);

    // Build OAuth authorize URL
    let oauth_authorize_url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        state.config.pm_oauth_authorize_url,
        state.config.pm_client_id,
        urlencoding::encode(&state.config.sso_callback_url),
        urlencoding::encode("profile email"),
        urlencoding::encode(&session_id),
        urlencoding::encode(&code_challenge),
    );

    // Bind the pending session to this browser (login-CSRF defence): the
    // callback only accepts `state` when it matches this cookie.
    Ok((
        [(
            axum::http::header::SET_COOKIE,
            build_sso_state_cookie(&session_id, PENDING_SSO_SESSION_TTL_MINUTES * 60),
        )],
        Redirect::temporary(&oauth_authorize_url),
    ))
}

/// Validate a user-supplied `redirect_uri` against
/// `AppConfig::allowed_redirect_origins`.
///
/// Match is done on the URL's origin (`scheme://host[:port]`) — the path,
/// query, and fragment can be anything. Returns `Err(reason)` when the URL
/// is malformed, missing a host, or whose origin is not in the allowlist
/// (including the empty/None case, which means "no redirects accepted").
fn ensure_redirect_uri_allowed(state: &AppState, raw: &str) -> Result<(), String> {
    let allowed = state
        .config
        .allowed_redirect_origins
        .as_deref()
        .unwrap_or(&[]);
    check_redirect_uri_allowed(raw, allowed)
}

/// Pure open-redirect guard for SSO redirect URIs (issue #820, P2).
///
/// Split out of [`ensure_redirect_uri_allowed`] so the security policy can be
/// exercised without constructing a full (DB-backed) `AppState`:
///
/// - Same-origin **relative** paths (`/dashboard`) are allowed unconditionally;
///   the browser resolves them against the trusted reality-web origin. Note
///   that protocol-relative URLs (`//evil.com`) — including the backslash-
///   obfuscated form (`/\evil.com`), which browsers normalise to `//evil.com`
///   — are NOT relative paths and fall through to allowlist matching.
/// - Absolute URLs must use `http`/`https` (blocks `javascript:`, `data:`,
///   `file:`, …) and their origin (`scheme://host[:port]`) must appear in
///   `allowed_origins`.
///
/// The relative-path decision is taken on a **browser-normalised** copy of the
/// input: browsers strip ASCII tab/newline/CR and treat `\` as `/` *before*
/// resolving a redirect target, so we must do the same. A literal check on the
/// raw bytes would miss a control char smuggled between the leading slash and a
/// backslash (`/<tab>\evil.com`), which the browser collapses to the foreign
/// authority `//evil.com` — an open-redirect bypass.
fn check_redirect_uri_allowed(raw: &str, allowed_origins: &[String]) -> Result<(), String> {
    // Normalise exactly as a browser does when resolving a Location/redirect
    // target: remove ASCII tab (U+0009), LF (U+000A) and CR (U+000D), then map
    // every backslash to a forward slash. The relative-path and allowlist
    // decisions below are taken on this normalised form so no control-char or
    // backslash obfuscation can smuggle a foreign authority past the check.
    let normalized: String = raw
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .map(|c| if c == '\\' { '/' } else { c })
        .collect();

    // Allow same-origin relative paths (e.g. "/dashboard") unconditionally —
    // the browser will resolve them against the reality-web origin that
    // initiated the flow, which by definition the user already trusts.
    //
    // After normalisation a leading "/" is a same-origin relative path ONLY
    // when the next char is not also "/": "//evil.com" (and its backslash /
    // control-char obfuscations, already collapsed above) resolve to a foreign
    // authority and must fall through to allowlist matching.
    if normalized.starts_with('/') && !normalized.starts_with("//") {
        return Ok(());
    }

    let parsed = url::Url::parse(&normalized).map_err(|e| format!("invalid URL: {}", e))?;
    // Only http(s) — block javascript:, data:, file:, etc.
    match parsed.scheme() {
        "http" | "https" => {}
        other => return Err(format!("scheme '{}' not allowed", other)),
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL has no host".to_string())?;
    let origin = match parsed.port() {
        Some(p) => format!("{}://{}:{}", parsed.scheme(), host, p),
        None => format!("{}://{}", parsed.scheme(), host),
    };

    if allowed_origins.iter().any(|o| o == &origin) {
        Ok(())
    } else {
        Err(format!("origin '{}' is not in the allowlist", origin))
    }
}

/// Drop pending PKCE sessions older than [`PENDING_SSO_SESSION_TTL_MINUTES`]
/// from `sessions`, relative to `now`.
///
/// Robustness / DoS hardening: `sso_login` stores one `PendingSsoSession` per
/// login attempt, but only the attempt whose `sso_callback` actually completes
/// is ever removed (by id). Abandoned logins — a user closing the tab, or an
/// attacker hammering `/login` — would otherwise accumulate in the in-memory
/// map forever. Such entries can never be redeemed anyway: `sso_callback`
/// already rejects any session past the same TTL. Pruning them when a new login
/// is stored therefore bounds the map to sessions created within the TTL window
/// without affecting any legitimate flow. Mirrors the accepted sweep-on-mint
/// hardening already applied to the mobile SSO token store (issue #820 / PR
/// #921).
fn prune_expired_sso_sessions(
    sessions: &mut std::collections::HashMap<String, PendingSsoSession>,
    now: chrono::DateTime<chrono::Utc>,
) {
    let ttl = chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES);
    sessions.retain(|_, s| now - s.created_at <= ttl);
}

/// Evict the oldest pending sessions so the map holds at most `max` entries —
/// a capacity cap complementing the TTL sweep in
/// [`prune_expired_sso_sessions`].
///
/// Robustness / DoS hardening: the TTL sweep only removes sessions older than
/// [`PENDING_SSO_SESSION_TTL_MINUTES`]. A burst of `/login` requests *within*
/// that window produces entries that are all still live, so the sweep evicts
/// none of them and the map could still grow one entry per request. This cap
/// bounds the map regardless of request rate.
///
/// Called on the mint path (`sso_login`) *after* the sweep and *before* the
/// insert, so it reduces the map to at most `max - 1` entries, leaving room for
/// the caller's about-to-be-inserted session without the post-insert size
/// exceeding `max`. Eviction is oldest-first (by `created_at`): the oldest
/// pending sessions are the closest to TTL expiry and the least likely to still
/// complete their callback, so dropping them is the least disruptive choice. A
/// `max` of 0 clears the map (defensive — no pending session may be held).
///
/// Performance (issue #3738): this runs under the `sso_sessions` mutex on the
/// mint path — i.e. during the exact `/login` flood the cap defends against —
/// so it must stay cheap. Two properties keep it so:
///
/// * **No full sort, no all-keys clone.** The age threshold is selected with an
///   O(n) [`select_nth_unstable`] over a vector of `created_at` stamps (which
///   are `Copy`, so *no* session-id key strings are cloned), followed by a
///   single [`HashMap::retain`]. The previous implementation cloned *every*
///   session-id key into a `Vec` and ran an O(n·log n) sort on each
///   over-capacity mint.
/// * **Hysteresis batch trim.** Rather than evicting a single entry per mint
///   once at the cap — which re-runs the O(n) scan on *every* subsequent mint
///   while the map sits full during a flood — it trims a batch down to a
///   low-water mark (`max - max/8`). The scan then runs only once per ~`max/8`
///   inserts; the cheap inserts in between hit the early `len <= target`
///   return, so the amortized per-mint cost is O(1).
///
/// [`select_nth_unstable`]: slice::select_nth_unstable
fn enforce_pending_sso_session_capacity(
    sessions: &mut std::collections::HashMap<String, PendingSsoSession>,
    max: usize,
) {
    if max == 0 {
        sessions.clear();
        return;
    }
    // Post-call size must stay at most `max - 1` so the caller's next insert
    // lands at <= max. This is the high-water mark that triggers a trim.
    let target = max - 1;
    if sessions.len() <= target {
        return;
    }

    // Over the high-water mark: trim a batch down to a low-water mark so this
    // O(n) scan amortizes across the next ~`batch` cheap inserts instead of
    // re-running on every mint while the map sits at capacity. `batch` is at
    // least 1, so for a tiny `max` this degrades to the exact "evict down to
    // max - 1" behaviour.
    let batch = (max / 8).max(1);
    let low_water = target.saturating_sub(batch - 1);
    let evict = sessions.len() - low_water;

    // Select the age threshold without cloning any key: collect only the
    // `created_at` stamps (`Copy`) and partition them so the `evict` oldest
    // occupy the low end. `select_nth_unstable` is O(n) average; `evict >= 1`
    // here because `sessions.len() > target >= low_water`.
    let mut ages: Vec<chrono::DateTime<chrono::Utc>> =
        sessions.values().map(|s| s.created_at).collect();
    ages.select_nth_unstable(evict - 1);
    let threshold = ages[evict - 1];

    // Drop every session at or older than the threshold. With distinct stamps
    // this removes exactly `evict`; ties at the threshold may remove a few
    // more, which is harmless — they are the oldest, nearest TTL expiry — and
    // still satisfies the `<= target` invariant (never fewer than `evict`).
    sessions.retain(|_, s| s.created_at > threshold);
}

/// SSO callback query parameters.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SsoCallbackQuery {
    /// Authorization code from PM OAuth
    pub code: Option<String>,
    /// State (session ID) for CSRF verification
    pub state: Option<String>,
    /// Error code if authorization failed
    pub error: Option<String>,
    /// Error description
    pub error_description: Option<String>,
}

/// Map a failed SSO-callback step into a sanitized client response: log the
/// full underlying error server-side and return only the fixed, generic
/// `client_message` to the caller under the stable machine-readable `code`.
///
/// SECURITY: the underlying error (`e`) from these steps routinely carries
/// detail that must never reach an unauthenticated SSO caller — sqlx/Postgres
/// schema information (table, column and constraint names, driver messages)
/// from the persistence steps, and the verbatim upstream/provider response body
/// from the PM OAuth token-exchange and userinfo calls (see
/// `exchange_code_for_tokens` / `get_user_info`, which wrap the raw provider
/// text). We log it server-side (so operators can still diagnose the failure)
/// and return only the generic `client_message` in the body. Mirrors the
/// log-then-generic convention used elsewhere in the reality-server routes
/// (e.g. `users.rs`, `inactive_pm_token_response`).
///
/// `status` is the HTTP status for the client (upstream failures stay a `400`;
/// persistence failures are a `500` via [`sso_callback_internal_error`]).
fn sso_callback_sanitized_error(
    status: StatusCode,
    code: &'static str,
    client_message: &'static str,
    e: &dyn std::fmt::Display,
) -> (StatusCode, Json<SsoError>) {
    tracing::error!(error = %e, code, status = %status, "SSO callback step failed");
    (status, Json(SsoError::new(code, client_message)))
}

/// `500` specialization of [`sso_callback_sanitized_error`] for SSO
/// persistence-step failures (user upsert, session creation). Used by every
/// SSO JSON handler that persists via a DB-backed service — the OAuth callback
/// as well as the mobile token exchange / validation and session-sync handlers
/// — so a raw `sqlx`/`anyhow` DB error (table, column and constraint names,
/// sometimes pool/TLS state) is logged server-side but never interpolated into
/// the client-facing `SsoError` body.
fn sso_callback_internal_error(
    code: &'static str,
    client_message: &'static str,
    e: &dyn std::fmt::Display,
) -> (StatusCode, Json<SsoError>) {
    sso_callback_sanitized_error(StatusCode::INTERNAL_SERVER_ERROR, code, client_message, e)
}

/// Classify whether a PM OAuth/SSO call failure means the PM identity provider
/// was *unreachable* — the TCP connect was refused, DNS/TLS failed, or the
/// connect-/request-timeout fired — as opposed to PM actively *rejecting* the
/// request with a non-2xx OAuth error response.
///
/// A transport failure is a service-availability problem (PM is down or
/// unreachable), so the SSO callback surfaces it as a retryable
/// `503 Service Unavailable`. A genuine upstream rejection (bad/expired auth
/// code) is the caller's problem and stays a `400`. Without this split a PM
/// outage looked like a client error — telling the browser the sign-in request
/// itself was malformed and not to retry — i.e. the graceful-fail silently
/// mis-degraded (task pm-integration-pm-api-client-timeout).
///
/// The PM-call helpers return `anyhow::Error`: a transport failure carries a
/// `reqwest::Error` source (connect/timeout), while a non-2xx rejection is
/// wrapped as a plain `anyhow!` string with no transport source — so walking the
/// error chain for a connect/timeout `reqwest::Error` cleanly separates the two.
fn pm_call_failed_unreachable(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|e| e.is_timeout() || e.is_connect())
    })
}

/// SSO callback - exchanges authorization code for tokens.
#[utoipa::path(
    get,
    path = "/api/v1/sso/callback",
    tag = "SSO",
    params(
        ("code" = Option<String>, Query, description = "Authorization code"),
        ("state" = Option<String>, Query, description = "State token"),
        ("error" = Option<String>, Query, description = "Error code"),
        ("error_description" = Option<String>, Query, description = "Error description")
    ),
    responses(
        (status = 302, description = "Redirect to original destination with session"),
        (status = 400, description = "Invalid callback parameters", body = SsoError),
        (status = 503, description = "Identity provider (PM) unreachable — retryable", body = SsoError)
    )
)]
pub async fn sso_callback(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Query(params): Query<SsoCallbackQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // Check for OAuth errors
    if let Some(error) = params.error {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(SsoError {
                error,
                error_description: params.error_description,
            }),
        ));
    }

    // Validate required parameters
    let code = params.code.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(SsoError::new("missing_code", "Authorization code required")),
        )
    })?;

    let session_id = params.state.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(SsoError::new("missing_state", "State parameter required")),
        )
    })?;

    // Login-CSRF defence: the callback must come from the browser that
    // started the flow, i.e. carry the `sso_state` cookie set by `sso_login`
    // with the same value as `state`. Checked BEFORE consuming the pending
    // session so a forged callback cannot burn the legitimate one.
    let cookie_state = extract_sso_state_cookie(&headers).unwrap_or_default();
    if !sso_state_matches(&cookie_state, &session_id) {
        tracing::warn!(
            "SSO callback state does not match the initiating browser's sso_state cookie"
        );
        return Err((
            StatusCode::BAD_REQUEST,
            Json(SsoError::new("invalid_state", "Invalid or expired session")),
        ));
    }

    // Retrieve and remove pending session
    let pending_session = state
        .sso_sessions
        .lock()
        .await
        .remove(&session_id)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(SsoError::new("invalid_state", "Invalid or expired session")),
            )
        })?;

    // Check session expiry (PENDING_SSO_SESSION_TTL_MINUTES max)
    if chrono::Utc::now() - pending_session.created_at
        > chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(SsoError::new("session_expired", "SSO session expired")),
        ));
    }

    // Exchange code for tokens with PM OAuth server.
    //
    // SECURITY: the error wraps the verbatim PM OAuth provider response body
    // (see `exchange_code_for_tokens`), which can carry provider-internal
    // detail — client ids, issuer/endpoint URLs, misconfiguration hints. Log
    // the full detail server-side and return only a generic client message
    // (log-then-generic convention, see `sso_callback_sanitized_error`).
    let tokens = exchange_code_for_tokens(&state, &code, &pending_session.code_verifier)
        .await
        .map_err(|e| {
            // Graceful-fail: a PM *outage* (connect refused / timeout) is a
            // retryable 503, not a 400 — see `pm_call_failed_unreachable`.
            let (status, code, message) = if pm_call_failed_unreachable(&e) {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "identity_provider_unavailable",
                    "The identity provider is temporarily unavailable. Please try again.",
                )
            } else {
                (
                    StatusCode::BAD_REQUEST,
                    "token_exchange_failed",
                    "Could not complete sign-in with the identity provider",
                )
            };
            sso_callback_sanitized_error(status, code, message, &e)
        })?;

    // Get user info from PM. Same sanitization: `get_user_info` wraps the raw
    // PM userinfo response body, which must not reach the client.
    let user_info = get_user_info(&state, &tokens.access_token)
        .await
        .map_err(|e| {
            // Graceful-fail: a PM outage during userinfo is likewise a 503.
            let (status, code, message) = if pm_call_failed_unreachable(&e) {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "identity_provider_unavailable",
                    "The identity provider is temporarily unavailable. Please try again.",
                )
            } else {
                (
                    StatusCode::BAD_REQUEST,
                    "user_info_failed",
                    "Could not retrieve your profile from the identity provider",
                )
            };
            sso_callback_sanitized_error(status, code, message, &e)
        })?;

    // Create or update local portal user
    let portal_user = state
        .user_service
        .upsert_sso_user(&user_info)
        .await
        .map_err(|e| {
            sso_callback_internal_error("user_create_failed", "Failed to create or update user", &e)
        })?;

    // Create portal session
    let session_token = state
        .session_service
        .create_session(portal_user.id, &tokens)
        .await
        .map_err(|e| {
            sso_callback_internal_error("session_create_failed", "Failed to create session", &e)
        })?;

    // Build redirect URL with session cookie.
    //
    // SECURITY (H1): re-validate the stored redirect_uri against the
    // current allowlist as defense in depth. The login handler already
    // validated it, but the allowlist may have shrunk since then (e.g.
    // operator removed a deprecated origin), and we want to refuse the
    // *current* admin policy, not the snapshot at login time.
    let redirect_uri = match pending_session.redirect_uri {
        Some(uri) if ensure_redirect_uri_allowed(&state, &uri).is_ok() => uri,
        Some(bad) => {
            tracing::warn!(
                redirect_uri = %bad,
                "Dropping stored redirect_uri that is no longer in the allowlist; falling back to '/'"
            );
            "/".to_string()
        }
        None => "/".to_string(),
    };

    // Set session cookie and redirect.
    //
    // P0-12 (gap-security-435-cookie-scope): Path scoped to /api/v1/sso so
    // the cookie is only sent on SSO API endpoints, not on every request to
    // the reality-server (listings, search, etc.).  SameSite=Strict is safe
    // here: the cookie is freshly SET in this response after the browser has
    // already completed the PM-OAuth redirect, so the SameSite attribute only
    // governs future requests originating from the reality-web SPA (same site).
    let session_cookie =
        build_portal_session_cookie(&session_token, 7 * 24 * 60 * 60).map_err(|e| {
            tracing::error!(error = e, "session token failed injection guard");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(SsoError::new(
                    "internal_error",
                    "Failed to build session cookie",
                )),
            )
        })?;
    Ok((
        axum::response::AppendHeaders([
            (axum::http::header::SET_COOKIE, session_cookie),
            // One-shot: clear the browser-binding cookie now that it's used.
            (
                axum::http::header::SET_COOKIE,
                build_sso_state_cookie("", 0),
            ),
        ]),
        Redirect::temporary(&redirect_uri),
    ))
}

/// Logout from SSO session.
#[utoipa::path(
    post,
    path = "/api/v1/sso/logout",
    tag = "SSO",
    responses(
        (status = 200, description = "Logged out successfully"),
        (status = 401, description = "Not authenticated")
    )
)]
pub async fn sso_logout(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    // Extract session token from cookie
    let session_token = extract_session_cookie(&headers).ok_or(StatusCode::UNAUTHORIZED)?;

    // Invalidate session
    state
        .session_service
        .invalidate_session(&session_token)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Clear session cookie. Must use the same Path/SameSite attributes as the
    // Set-Cookie that installed it so browsers actually expire the stored cookie.
    let clear_cookie =
        build_portal_session_cookie("", 0).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [(axum::http::header::SET_COOKIE, clear_cookie)],
        StatusCode::OK,
    ))
}

// ==================== Mobile Deep-Link SSO ====================

/// Request to create mobile SSO token.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateMobileSsoTokenRequest {
    /// PM access token to verify user identity
    pub pm_access_token: String,
}

/// Mobile SSO token response.
#[derive(Debug, Serialize, ToSchema)]
pub struct MobileSsoTokenResponse {
    /// Short-lived SSO token for deep-link
    pub sso_token: String,
    /// Token expiry in seconds (5 minutes)
    pub expires_in: u64,
    /// Deep-link URL format
    pub deep_link: String,
}

/// Create a short-lived mobile SSO token.
#[utoipa::path(
    post,
    path = "/api/v1/sso/mobile/token",
    tag = "SSO",
    request_body = CreateMobileSsoTokenRequest,
    responses(
        (status = 200, description = "SSO token created", body = MobileSsoTokenResponse),
        (status = 401, description = "Invalid PM token", body = SsoError)
    )
)]
pub async fn create_mobile_sso_token(
    State(state): State<AppState>,
    Json(request): Json<CreateMobileSsoTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // Validate PM access token by introspecting it
    let token_info = introspect_pm_token(&state, &request.pm_access_token)
        .await
        .map_err(|e| {
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("invalid_token", &e.to_string())),
            )
        })?;

    if !token_info.active {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(SsoError::new("token_inactive", "PM token is not active")),
        ));
    }

    // Get user info
    let user_info = get_user_info(&state, &request.pm_access_token)
        .await
        .map_err(|e| {
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("user_info_failed", &e.to_string())),
            )
        })?;

    // Create short-lived SSO token (5 minutes, one-time use)
    let sso_token = state
        .sso_token_service
        .create_mobile_token(&user_info, chrono::Duration::minutes(5))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(SsoError::new("token_create_failed", &e.to_string())),
            )
        })?;

    Ok(Json(MobileSsoTokenResponse {
        sso_token: sso_token.clone(),
        expires_in: 300, // 5 minutes
        deep_link: format!("reality://sso?token={}", urlencoding::encode(&sso_token)),
    }))
}

/// Request to validate mobile SSO token.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ValidateMobileSsoTokenRequest {
    /// SSO token from deep-link
    pub sso_token: String,
}

/// Session response after mobile SSO validation.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionResponse {
    /// Session token for API authentication
    pub session_token: String,
    /// User information
    pub user: SsoUserInfo,
    /// Session expiry in seconds
    pub expires_in: u64,
}

/// Validate mobile SSO token and create session.
#[utoipa::path(
    post,
    path = "/api/v1/sso/mobile/validate",
    tag = "SSO",
    request_body = ValidateMobileSsoTokenRequest,
    responses(
        (status = 200, description = "Session created", body = SessionResponse),
        (status = 401, description = "Invalid or expired token", body = SsoError)
    )
)]
pub async fn validate_mobile_sso_token(
    State(state): State<AppState>,
    Json(request): Json<ValidateMobileSsoTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // Validate and consume SSO token (one-time use)
    let user_info = state
        .sso_token_service
        .validate_and_consume_token(&request.sso_token)
        .await
        .map_err(|e| {
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("invalid_token", &e.to_string())),
            )
        })?;

    // Create or update portal user
    let portal_user = state
        .user_service
        .upsert_sso_user(&user_info)
        .await
        .map_err(|e| {
            sso_callback_internal_error("user_create_failed", "Failed to create or update user", &e)
        })?;

    // Create session
    let session_token = state
        .session_service
        .create_mobile_session(portal_user.id)
        .await
        .map_err(|e| {
            sso_callback_internal_error("session_create_failed", "Failed to create session", &e)
        })?;

    Ok(Json(SessionResponse {
        session_token,
        user: user_info,
        expires_in: 7 * 24 * 60 * 60, // 7 days
    }))
}

// ==================== Session Management ====================

/// Get current session information.
#[utoipa::path(
    get,
    path = "/api/v1/sso/session",
    tag = "SSO",
    responses(
        (status = 200, description = "Session info", body = SessionInfo),
        (status = 401, description = "Not authenticated")
    )
)]
pub async fn get_session(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    let session_token = extract_session_token(&headers).ok_or(StatusCode::UNAUTHORIZED)?;

    let session_info = state
        .session_service
        .get_session(&session_token)
        .await
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    Ok(Json(session_info))
}

/// Refresh session with PM tokens.
#[utoipa::path(
    post,
    path = "/api/v1/sso/refresh",
    tag = "SSO",
    responses(
        (status = 200, description = "Session refreshed", body = SessionInfo),
        (status = 401, description = "Session expired or invalid")
    )
)]
pub async fn refresh_session(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    let session_token = extract_session_token(&headers).ok_or(StatusCode::UNAUTHORIZED)?;

    let session_info = state
        .session_service
        .refresh_session(&session_token)
        .await
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    Ok(Json(session_info))
}

// ==================== Types ====================

/// SSO error response.
#[derive(Debug, Serialize, ToSchema)]
pub struct SsoError {
    pub error: String,
    pub error_description: Option<String>,
}

impl SsoError {
    pub fn new(error: &str, description: &str) -> Self {
        Self {
            error: error.to_string(),
            error_description: Some(description.to_string()),
        }
    }
}

/// User info from PM OAuth.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SsoUserInfo {
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub avatar_url: Option<String>,
}

/// Session information.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionInfo {
    pub user_id: uuid::Uuid,
    pub email: String,
    pub name: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

/// Pending SSO session for PKCE flow.
///
/// SECURITY (H1): no `state: Option<String>` field — the OAuth `state`
/// parameter on the upstream authorize URL is the **server-generated
/// `session_id`** (the map key), never user input. A previous shape stored
/// a `params.state` echoed from the request and never used it, which was
/// misleading code: it suggested CSRF protection that did not exist.
#[derive(Debug)]
pub struct PendingSsoSession {
    pub code_verifier: String,
    pub redirect_uri: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Token response from PM OAuth.
#[derive(Debug, Deserialize)]
pub struct OAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub expires_in: u64,
}

/// Token introspection response.
#[derive(Debug, Deserialize)]
pub struct TokenIntrospectionResponse {
    pub active: bool,
    pub sub: Option<String>,
    pub client_id: Option<String>,
    pub scope: Option<String>,
}

// ==================== Helper Functions ====================

/// Generate PKCE code verifier (43-128 chars).
///
/// Uses OS CSPRNG directly — the verifier is the proof-of-possession secret
/// that makes PKCE effective against authorization-code interception attacks,
/// so it must be unpredictable even under adversarial timing.
///
/// Returns `Err` if the OS entropy source is unavailable rather than panicking
/// the worker — the caller surfaces this as a `503 Service Unavailable`.
fn generate_code_verifier() -> Result<String, String> {
    use rand::TryRng;
    let mut bytes = [0u8; 32];
    rand::rngs::SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|e| format!("OS RNG unavailable: {e}"))?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        bytes,
    ))
}

/// Generate PKCE code challenge from verifier.
fn generate_code_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(verifier.as_bytes());
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, hash)
}

/// Exchange authorization code for tokens.
async fn exchange_code_for_tokens(
    state: &AppState,
    code: &str,
    code_verifier: &str,
) -> Result<OAuthTokens, anyhow::Error> {
    let response = state
        .pm_oauth_client
        .post(&state.config.pm_oauth_token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &state.config.sso_callback_url),
            ("client_id", &state.config.pm_client_id),
            ("client_secret", &state.config.pm_client_secret),
            ("code_verifier", code_verifier),
        ])
        .send()
        .await?;

    if !response.status().is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!("Token exchange failed: {}", error_text));
    }

    Ok(response.json().await?)
}

/// Get user info from PM OAuth server.
async fn get_user_info(state: &AppState, access_token: &str) -> Result<SsoUserInfo, anyhow::Error> {
    let response = state
        .pm_oauth_client
        .get(&state.config.pm_userinfo_url)
        .bearer_auth(access_token)
        .send()
        .await?;

    if !response.status().is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!("Failed to get user info: {}", error_text));
    }

    Ok(response.json().await?)
}

/// Introspect PM token with caching (Epic 104.2).
///
/// Uses cached validation result if available and not expired (60 second TTL).
/// This reduces load on the PM API and improves response times for repeated
/// token validations.
async fn introspect_pm_token(
    state: &AppState,
    token: &str,
) -> Result<TokenIntrospectionResponse, anyhow::Error> {
    introspect_pm_token_inner(
        &state.token_cache,
        &state.pm_oauth_client,
        &state.config.pm_introspect_url,
        &state.config.pm_client_id,
        &state.config.pm_client_secret,
        token,
    )
    .await
}

/// DB-free core of [`introspect_pm_token`], taking only the token cache and the
/// PM introspection endpoint config so the negative-cache-poisoning invariant
/// is unit-testable without an `AppState`/database.
///
/// Negative-cache poisoning guard: an introspection *failure* — a PM 5xx
/// outage, a 502/504 gateway error, or a transport error — tells us nothing
/// about the token's real state. RFC 7662 reports a genuinely inactive token as
/// an HTTP 2xx carrying `{"active": false}`, so a real "inactive" verdict is
/// always recorded via the success path below. We therefore cache ONLY
/// successful responses; a non-2xx status returns an error WITHOUT writing the
/// cache, so a transient PM outage cannot deny every session presenting that
/// token for the full cache TTL (Epic 104.2).
async fn introspect_pm_token_inner(
    token_cache: &crate::state::TokenValidationCache,
    client: &reqwest::Client,
    introspect_url: &str,
    client_id: &str,
    client_secret: &str,
    token: &str,
) -> Result<TokenIntrospectionResponse, anyhow::Error> {
    // Story 104.2: Check cache first
    if let Some(cached) = token_cache.get(token).await {
        tracing::debug!(active = cached.active, "SSO token validation cache hit");
        return Ok(TokenIntrospectionResponse {
            active: cached.active,
            sub: cached.sub,
            client_id: None,
            scope: cached.scope,
        });
    }

    // Cache miss - perform actual introspection
    tracing::debug!("SSO token validation cache miss, calling PM API");
    let response = client
        .post(introspect_url)
        .form(&[
            ("token", token),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ])
        .send()
        .await?;

    let status = response.status();
    if !status.is_success() {
        let error_text = response.text().await.unwrap_or_default();
        // Do NOT cache: a non-2xx introspection response (PM 5xx/outage,
        // gateway error, auth misconfig) is not a genuine `active=false`
        // verdict. Caching it as inactive would poison the negative cache and
        // deny otherwise-valid sessions for the full TTL during a transient PM
        // introspection outage.
        return Err(anyhow::anyhow!(
            "Token introspection failed ({status}): {error_text}"
        ));
    }

    let result: TokenIntrospectionResponse = response.json().await?;

    // Story 104.2: Cache the definitive validation result — including a genuine
    // `active=false`, which arrives here as an HTTP 2xx per RFC 7662.
    token_cache
        .set(
            token,
            result.active,
            result.sub.clone(),
            result.scope.clone(),
        )
        .await;

    tracing::debug!(active = result.active, "SSO token validated and cached");

    Ok(result)
}

// ==================== Story 96.3: SSO Token Exchange & Session Sync ====================

/// PM role to Reality Portal role mapping.
/// Maps Property Management roles to Reality Portal access levels.
pub mod role_mapping {
    /// PM role constants.
    pub mod pm_roles {
        pub const OWNER: &str = "owner";
        pub const MANAGER: &str = "manager";
        pub const TECHNICAL_MANAGER: &str = "technical_manager";
        pub const TENANT: &str = "tenant";
        pub const RESIDENT: &str = "resident";
        pub const PROPERTY_MANAGER: &str = "property_manager";
        pub const REAL_ESTATE_AGENT: &str = "real_estate_agent";
    }

    /// Reality Portal access levels.
    pub mod portal_roles {
        pub const AGENT: &str = "agent"; // Can manage listings
        pub const PROPERTY_OWNER: &str = "property_owner"; // Can list own properties
        pub const VERIFIED_USER: &str = "verified_user"; // Verified identity
        pub const USER: &str = "user"; // Basic portal user
    }

    /// Map PM role to Reality Portal role.
    pub fn map_pm_role_to_portal(pm_role: &str) -> &'static str {
        match pm_role {
            "real_estate_agent" => portal_roles::AGENT,
            "property_manager" => portal_roles::AGENT,
            "manager" => portal_roles::PROPERTY_OWNER,
            "owner" => portal_roles::PROPERTY_OWNER,
            "technical_manager" => portal_roles::VERIFIED_USER,
            "tenant" | "resident" => portal_roles::USER,
            _ => portal_roles::USER,
        }
    }

    /// Check if a PM role grants listing management access.
    pub fn can_manage_listings(pm_role: &str) -> bool {
        matches!(
            pm_role,
            "real_estate_agent" | "property_manager" | "manager" | "owner"
        )
    }

    /// Get all permissions for a portal role.
    pub fn get_portal_permissions(portal_role: &str) -> Vec<&'static str> {
        match portal_role {
            portal_roles::AGENT => vec![
                "listings:create",
                "listings:update",
                "listings:delete",
                "inquiries:manage",
                "analytics:view",
            ],
            portal_roles::PROPERTY_OWNER => {
                vec!["listings:create", "listings:update", "inquiries:view"]
            }
            portal_roles::VERIFIED_USER => vec!["inquiries:create", "favorites:manage"],
            portal_roles::USER => vec!["favorites:manage"],
            _ => vec![],
        }
    }
}

/// Request to exchange PM token for Reality Portal session.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ExchangeTokenRequest {
    /// PM access token to exchange.
    pub pm_access_token: String,
    /// Optional: specific PM roles to include (for role filtering).
    pub roles: Option<Vec<String>>,
}

/// Response with Reality Portal session and mapped roles.
#[derive(Debug, Serialize, ToSchema)]
pub struct ExchangeTokenResponse {
    /// Reality Portal session token.
    pub session_token: String,
    /// User information.
    pub user: SsoUserInfo,
    /// Mapped Reality Portal role.
    pub portal_role: String,
    /// Permissions granted.
    pub permissions: Vec<String>,
    /// Original PM roles.
    pub pm_roles: Vec<String>,
    /// Session expiry in seconds.
    pub expires_in: u64,
}

/// Exchange PM access token for Reality Portal session.
///
/// This endpoint allows PM users to access Reality Portal with their existing
/// credentials, mapping PM roles to appropriate portal permissions.
#[utoipa::path(
    post,
    path = "/api/v1/sso/exchange",
    tag = "SSO",
    request_body = ExchangeTokenRequest,
    responses(
        (status = 200, description = "Token exchanged successfully", body = ExchangeTokenResponse),
        (status = 401, description = "Invalid PM token", body = SsoError)
    )
)]
pub async fn exchange_pm_token(
    State(state): State<AppState>,
    Json(request): Json<ExchangeTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    tracing::info!("Exchanging PM token for Reality Portal session");

    // Introspect PM token to validate and get user info
    let token_info = introspect_pm_token(&state, &request.pm_access_token)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "Failed to introspect PM token");
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("invalid_token", &e.to_string())),
            )
        })?;

    if !token_info.active {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(SsoError::new("token_inactive", "PM token is not active")),
        ));
    }

    // Get user info from PM
    let user_info = get_user_info(&state, &request.pm_access_token)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "Failed to get user info from PM");
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("user_info_failed", &e.to_string())),
            )
        })?;

    // Derive PM roles authoritatively from the introspected token scope.
    // Client-supplied `request.roles` may only narrow this set, never expand
    // it (security #2249 — portal privilege escalation).
    let pm_roles = derive_pm_roles(token_info.scope.as_deref(), request.roles.as_deref());

    // Map PM roles to portal role (use highest privilege)
    let portal_role = pm_roles
        .iter()
        .map(|r| role_mapping::map_pm_role_to_portal(r))
        .max_by_key(|r| match *r {
            role_mapping::portal_roles::AGENT => 4,
            role_mapping::portal_roles::PROPERTY_OWNER => 3,
            role_mapping::portal_roles::VERIFIED_USER => 2,
            _ => 1,
        })
        .unwrap_or(role_mapping::portal_roles::USER);

    let permissions: Vec<String> = role_mapping::get_portal_permissions(portal_role)
        .iter()
        .map(|s| s.to_string())
        .collect();

    // Create or update portal user
    let portal_user = state
        .user_service
        .upsert_sso_user(&user_info)
        .await
        .map_err(|e| {
            sso_callback_internal_error("user_create_failed", "Failed to create or update user", &e)
        })?;

    // Create session (role is stored with user, not in session)
    let session_token = state
        .session_service
        .create_mobile_session(portal_user.id)
        .await
        .map_err(|e| {
            sso_callback_internal_error("session_create_failed", "Failed to create session", &e)
        })?;

    tracing::info!(
        user_id = %user_info.user_id,
        portal_role = %portal_role,
        pm_roles = ?pm_roles,
        "PM token exchanged successfully"
    );

    Ok(Json(ExchangeTokenResponse {
        session_token,
        user: user_info,
        portal_role: portal_role.to_string(),
        permissions,
        pm_roles,
        expires_in: 7 * 24 * 60 * 60, // 7 days
    }))
}

/// Request to sync session between PM and Reality Portal.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SyncSessionRequest {
    /// PM session token or access token.
    pub pm_token: String,
    /// Current Reality Portal session token (if exists).
    pub portal_session: Option<String>,
}

/// Session sync response.
#[derive(Debug, Serialize, ToSchema)]
pub struct SyncSessionResponse {
    /// Whether sync was successful.
    pub synced: bool,
    /// Updated or new portal session token.
    pub session_token: String,
    /// Whether session was refreshed.
    pub refreshed: bool,
    /// Session status.
    pub status: String,
}

/// Decide the response when a PM token is found inactive during session sync,
/// given the outcome of the portal-session invalidation attempt.
///
/// * `None` — no portal session was supplied, so there was nothing to
///   invalidate: report the PM session as expired (`401`).
/// * `Some(Ok(()))` — the portal session was invalidated: report the PM
///   session as expired (`401`).
/// * `Some(Err(_))` — invalidation FAILED. We must not claim the session was
///   invalidated; surface a `500` so the caller treats the portal session as
///   still live (and can retry) rather than trusting a false "invalidated"
///   signal.
fn inactive_pm_token_response(
    invalidate_result: Option<Result<(), anyhow::Error>>,
) -> (StatusCode, SsoError) {
    match invalidate_result {
        Some(Err(e)) => {
            tracing::error!(
                error = %e,
                "Failed to invalidate portal session after PM token went inactive"
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                SsoError::new(
                    "session_invalidation_failed",
                    "PM session is inactive but the portal session could not be invalidated",
                ),
            )
        }
        Some(Ok(())) | None => (
            StatusCode::UNAUTHORIZED,
            SsoError::new(
                "pm_session_expired",
                "PM session has expired, portal session invalidated",
            ),
        ),
    }
}

/// Synchronize session state between PM and Reality Portal.
///
/// This ensures that logout in PM invalidates the Reality Portal session,
/// and that role changes are propagated.
#[utoipa::path(
    post,
    path = "/api/v1/sso/sync",
    tag = "SSO",
    request_body = SyncSessionRequest,
    responses(
        (status = 200, description = "Session synchronized", body = SyncSessionResponse),
        (status = 401, description = "PM session invalid", body = SsoError)
    )
)]
pub async fn sync_session(
    State(state): State<AppState>,
    Json(request): Json<SyncSessionRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    tracing::info!("Syncing session between PM and Reality Portal");

    // Validate PM token is still active
    let token_info = introspect_pm_token(&state, &request.pm_token)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "PM token introspection failed during sync");
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("pm_session_invalid", &e.to_string())),
            )
        })?;

    // If PM token is inactive, invalidate the portal session. The
    // invalidation error MUST NOT be swallowed: if the portal session cannot
    // be torn down we must surface that failure instead of falsely reporting
    // it as invalidated — otherwise the portal session outlives the
    // deactivated PM token and the caller is lulled into believing the SSO
    // session is dead when it is still usable (security regression).
    if !token_info.active {
        let invalidate_result = match &request.portal_session {
            Some(portal_session) => Some(
                state
                    .session_service
                    .invalidate_session(portal_session)
                    .await,
            ),
            None => None,
        };

        if matches!(invalidate_result, Some(Ok(()))) {
            tracing::info!("Invalidated portal session due to inactive PM token");
        }

        let (status, err) = inactive_pm_token_response(invalidate_result);
        return Err((status, Json(err)));
    }

    // Get current user info
    let user_info = get_user_info(&state, &request.pm_token)
        .await
        .map_err(|e| {
            (
                StatusCode::UNAUTHORIZED,
                Json(SsoError::new("user_info_failed", &e.to_string())),
            )
        })?;

    // If portal session exists, refresh it; otherwise create new
    let (session_token, refreshed) = if let Some(portal_session) = &request.portal_session {
        match state.session_service.refresh_session(portal_session).await {
            Ok(_info) => (portal_session.clone(), true),
            Err(_) => {
                // Session invalid, create new one
                let portal_user = state
                    .user_service
                    .upsert_sso_user(&user_info)
                    .await
                    .map_err(|e| {
                        sso_callback_internal_error(
                            "user_create_failed",
                            "Failed to create or update user",
                            &e,
                        )
                    })?;

                let new_session = state
                    .session_service
                    .create_mobile_session(portal_user.id)
                    .await
                    .map_err(|e| {
                        sso_callback_internal_error(
                            "session_create_failed",
                            "Failed to create session",
                            &e,
                        )
                    })?;

                (new_session, false)
            }
        }
    } else {
        // No portal session, create new one
        let portal_user = state
            .user_service
            .upsert_sso_user(&user_info)
            .await
            .map_err(|e| {
                sso_callback_internal_error(
                    "user_create_failed",
                    "Failed to create or update user",
                    &e,
                )
            })?;

        let new_session = state
            .session_service
            .create_mobile_session(portal_user.id)
            .await
            .map_err(|e| {
                sso_callback_internal_error("session_create_failed", "Failed to create session", &e)
            })?;

        (new_session, false)
    };

    Ok(Json(SyncSessionResponse {
        synced: true,
        session_token,
        refreshed,
        status: "active".to_string(),
    }))
}

/// Mapped roles response.
#[derive(Debug, Serialize, ToSchema)]
pub struct MappedRolesResponse {
    /// PM role to portal role mappings.
    pub role_mappings: Vec<RoleMapping>,
    /// All available portal roles.
    pub portal_roles: Vec<PortalRoleInfo>,
}

/// Individual role mapping.
#[derive(Debug, Serialize, ToSchema)]
pub struct RoleMapping {
    /// PM role name.
    pub pm_role: String,
    /// Mapped portal role.
    pub portal_role: String,
    /// Whether this role can manage listings.
    pub can_manage_listings: bool,
}

/// Portal role information.
#[derive(Debug, Serialize, ToSchema)]
pub struct PortalRoleInfo {
    /// Role identifier.
    pub role: String,
    /// Role description.
    pub description: String,
    /// Permissions granted.
    pub permissions: Vec<String>,
}

/// Get role mappings between PM and Reality Portal.
///
/// Returns the mapping configuration for PM roles to Reality Portal roles,
/// useful for UI display and permission checking.
#[utoipa::path(
    get,
    path = "/api/v1/sso/roles",
    tag = "SSO",
    responses(
        (status = 200, description = "Role mappings", body = MappedRolesResponse)
    )
)]
pub async fn get_mapped_roles(State(_state): State<AppState>) -> impl IntoResponse {
    let role_mappings = vec![
        RoleMapping {
            pm_role: role_mapping::pm_roles::REAL_ESTATE_AGENT.to_string(),
            portal_role: role_mapping::portal_roles::AGENT.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::PROPERTY_MANAGER.to_string(),
            portal_role: role_mapping::portal_roles::AGENT.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::MANAGER.to_string(),
            portal_role: role_mapping::portal_roles::PROPERTY_OWNER.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::OWNER.to_string(),
            portal_role: role_mapping::portal_roles::PROPERTY_OWNER.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::TECHNICAL_MANAGER.to_string(),
            portal_role: role_mapping::portal_roles::VERIFIED_USER.to_string(),
            can_manage_listings: false,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::TENANT.to_string(),
            portal_role: role_mapping::portal_roles::USER.to_string(),
            can_manage_listings: false,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::RESIDENT.to_string(),
            portal_role: role_mapping::portal_roles::USER.to_string(),
            can_manage_listings: false,
        },
    ];

    let portal_roles = vec![
        PortalRoleInfo {
            role: role_mapping::portal_roles::AGENT.to_string(),
            description: "Real estate agent with full listing management".to_string(),
            permissions: role_mapping::get_portal_permissions(role_mapping::portal_roles::AGENT)
                .iter()
                .map(|s| s.to_string())
                .collect(),
        },
        PortalRoleInfo {
            role: role_mapping::portal_roles::PROPERTY_OWNER.to_string(),
            description: "Property owner who can list own properties".to_string(),
            permissions: role_mapping::get_portal_permissions(
                role_mapping::portal_roles::PROPERTY_OWNER,
            )
            .iter()
            .map(|s| s.to_string())
            .collect(),
        },
        PortalRoleInfo {
            role: role_mapping::portal_roles::VERIFIED_USER.to_string(),
            description: "Verified user with enhanced access".to_string(),
            permissions: role_mapping::get_portal_permissions(
                role_mapping::portal_roles::VERIFIED_USER,
            )
            .iter()
            .map(|s| s.to_string())
            .collect(),
        },
        PortalRoleInfo {
            role: role_mapping::portal_roles::USER.to_string(),
            description: "Basic portal user".to_string(),
            permissions: role_mapping::get_portal_permissions(role_mapping::portal_roles::USER)
                .iter()
                .map(|s| s.to_string())
                .collect(),
        },
    ];

    Json(MappedRolesResponse {
        role_mappings,
        portal_roles,
    })
}

// ==================== Cookie helpers ====================

/// Build a `Set-Cookie` header value for the `portal_session` cookie.
///
/// Centralized so the SSO callback and logout handlers always use identical
/// attributes.
///
/// ## Security attributes (P0-12 / gap-security-435-cookie-scope)
///
/// | Attribute      | Value              | Rationale                                  |
/// |---------------|--------------------|--------------------------------------------|
/// | `HttpOnly`    | always set         | Prevents JS access — XSS cannot steal the  |
/// |               |                    | token even if script runs on the page.      |
/// | `Secure`      | always set         | Cookie only sent over HTTPS.               |
/// | `SameSite`    | `Strict`           | Only sent on same-site requests; stops     |
/// |               |                    | CSRF via cross-site top-level navigations. |
/// | `Path`        | `/api/v1/sso`      | Scoped to SSO endpoints only — the cookie  |
/// |               |                    | is **not** sent on listing/search requests. |
///
/// Pass `max_age_seconds = 0` and `value = ""` to emit a clear-cookie header.
/// Build a `Set-Cookie` value for the `portal_session` cookie.
///
/// Returns `Err` if `value` contains characters that would allow cookie-header
/// injection (semicolons, CRLF, non-ASCII, etc.).  Empty value is allowed —
/// the clear-cookie path uses `value=""` with `max_age_seconds=0`.
fn build_portal_session_cookie(value: &str, max_age_seconds: i64) -> Result<String, &'static str> {
    // RFC 6265 cookie-octet allowlist: visible US-ASCII except `;` `,` `"` `\`
    // and whitespace.  Mirrors the guard in api-server's build_refresh_cookie so
    // both helpers are architecturally equivalent (P0-12 parity fix).
    if !value.is_empty()
        && !value.bytes().all(|b| {
            (0x21..=0x7E).contains(&b) && b != b';' && b != b',' && b != b'"' && b != b'\\'
        })
    {
        return Err("invalid session-token characters for Set-Cookie");
    }
    Ok(format!(
        "portal_session={value}; Path=/api/v1/sso; HttpOnly; Secure; SameSite=Strict; Max-Age={max_age_seconds}"
    ))
}

/// Name of the short-lived cookie binding a pending SSO login to the browser
/// that initiated it (login-CSRF defence, see `sso_login` / `sso_callback`).
const SSO_STATE_COOKIE: &str = "sso_state";

/// Build the `Set-Cookie` value for the `sso_state` browser-binding cookie.
///
/// `SameSite=Lax` (not `Strict`) is required: the cookie must be sent on the
/// cross-site top-level redirect back from the PM authorize page to the
/// callback. Path is scoped to the callback only. `value` is always a
/// server-generated UUID (or empty to clear), so no escaping is needed.
fn build_sso_state_cookie(value: &str, max_age_seconds: i64) -> String {
    format!(
        "{SSO_STATE_COOKIE}={value}; Path=/api/v1/sso/callback; HttpOnly; Secure; SameSite=Lax; Max-Age={max_age_seconds}"
    )
}

/// Read the `sso_state` cookie from the request headers, if present.
fn extract_sso_state_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    extract_cookie(headers, SSO_STATE_COOKIE)
}

/// Constant-time comparison of the `sso_state` cookie against the callback
/// `state`. An empty cookie never matches.
fn sso_state_matches(cookie_value: &str, state: &str) -> bool {
    // `ct_eq` returns false on a length mismatch without comparing bytes.
    !cookie_value.is_empty() && bool::from(cookie_value.as_bytes().ct_eq(state.as_bytes()))
}

/// Extract roles from OAuth scope string.
fn extract_roles_from_scope(scope: Option<&str>) -> Option<Vec<String>> {
    scope.map(|s| {
        s.split_whitespace()
            .filter(|part| part.starts_with("role:"))
            .map(|part| part.strip_prefix("role:").unwrap_or(part).to_string())
            .collect()
    })
}

/// Derive the caller's authoritative PM roles for portal-role mapping.
///
/// Security (#2249 — portal privilege escalation): roles are derived **only**
/// from the introspected PM token's OAuth `scope`. Client-supplied `requested`
/// roles (`ExchangeTokenRequest.roles`) may only ever *narrow* (intersect) that
/// authoritative set — they can never expand it, nor act as a fallback source
/// when the scope carries no roles.
///
/// Previously the handler used
/// `extract_roles_from_scope(scope).or_else(|| requested)`, which turned the
/// client-supplied filter into a role *source*: a holder of any active but
/// role-less PM token could self-assign an elevated portal role simply by
/// sending `roles: ["agent"]`. The intersection below closes that hole while
/// preserving the intended "client may filter down to a subset" behaviour.
fn derive_pm_roles(scope: Option<&str>, requested: Option<&[String]>) -> Vec<String> {
    let scope_roles = extract_roles_from_scope(scope).unwrap_or_default();
    match requested {
        // Narrowing filter: keep only authoritative roles the client also asked
        // for. An empty or non-overlapping filter yields an empty set (→ lowest
        // privilege), never an expansion.
        Some(filter) => scope_roles
            .into_iter()
            .filter(|r| filter.iter().any(|f| f == r))
            .collect(),
        // No filter supplied: use the authoritative scope roles as-is.
        None => scope_roles,
    }
}

// ============ Pending-session prune tests ============

#[cfg(test)]
mod pending_session_prune_tests {
    use super::{prune_expired_sso_sessions, PendingSsoSession, PENDING_SSO_SESSION_TTL_MINUTES};
    use std::collections::HashMap;

    fn session(created_at: chrono::DateTime<chrono::Utc>) -> PendingSsoSession {
        PendingSsoSession {
            code_verifier: "verifier".to_string(),
            redirect_uri: None,
            created_at,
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
    use super::{enforce_pending_sso_session_capacity, PendingSsoSession};
    use std::collections::HashMap;

    /// Build a session created `age_secs` seconds before `base` so tests can
    /// order entries by age deterministically.
    fn session_at(base: chrono::DateTime<chrono::Utc>, age_secs: i64) -> PendingSsoSession {
        PendingSsoSession {
            code_verifier: "verifier".to_string(),
            redirect_uri: None,
            created_at: base - chrono::Duration::seconds(age_secs),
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

// ============ PM-role derivation security tests (#2249) ============

#[cfg(test)]
mod pm_role_derivation_tests {
    use super::derive_pm_roles;
    use super::role_mapping::{self, portal_roles};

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
    use super::inactive_pm_token_response;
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
mod sso_callback_error_sanitization_tests {
    use super::{sso_callback_internal_error, sso_callback_sanitized_error};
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
        let serialized = serde_json::to_string(&body.0).expect("serialize SsoError");
        assert!(
            !serialized.contains("invalid_client")
                && !serialized.contains("client secret")
                && !serialized.contains("reality-portal-prod")
                && !serialized.contains("pm-oauth.internal"),
            "raw upstream/provider error detail leaked into client body: {serialized}"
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
        let serialized = serde_json::to_string(&body.0).expect("serialize SsoError");
        assert!(
            !serialized.contains("portal_users")
                && !serialized.contains("not-null")
                && !serialized.contains("column"),
            "raw DB error detail leaked into client body: {serialized}"
        );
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
    use super::introspect_pm_token_inner;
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
    use super::pm_call_failed_unreachable;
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

// ==================== Cookie security unit tests (P0-12) ====================

#[cfg(test)]
mod cookie_security_tests {
    use super::build_portal_session_cookie;
    use super::{build_sso_state_cookie, extract_sso_state_cookie, sso_state_matches};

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
        let path_attr = cookie
            .split(';')
            .find(|seg| seg.trim().starts_with("Path="))
            .expect("Path attribute must be present");
        assert_eq!(
            path_attr.trim(),
            "Path=/api/v1/sso",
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

        let extract_path = |c: &str| -> String {
            c.split(';')
                .find(|seg| seg.trim().starts_with("Path="))
                .map(|seg| seg.trim().to_string())
                .unwrap_or_default()
        };

        assert_eq!(
            extract_path(&set_cookie),
            extract_path(&clear_cookie),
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
    use super::check_redirect_uri_allowed;
    use super::role_mapping::{self, portal_roles};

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
    use super::{generate_code_challenge, generate_code_verifier};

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
    use super::sso_callback_internal_error;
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
        let serialized = serde_json::to_string(&body.0).expect("serialize SsoError");
        for needle in [
            "portal_sessions",
            "portal_sessions_user_id_fkey",
            "constraint",
            "foreign key",
            "error returned from database",
        ] {
            assert!(
                !serialized.contains(needle),
                "raw DB error detail `{needle}` leaked into client body: {serialized}"
            );
        }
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
        let src = include_str!("sso.rs");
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

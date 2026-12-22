//! Web SSO flow handlers (`/api/v1/sso/{login,callback,logout}`) and their
//! query types, plus the PKCE verifier/challenge helpers used by `sso_login`.
//!
//! Split out of `sso/mod.rs` for navigability; the handlers, query types and
//! their utoipa `__path_*` items are re-exported from the parent module so the
//! router here, the OpenAPI registration in `main.rs`, and the tests still
//! reach them as `routes::sso::{sso_login, sso_callback, sso_logout,
//! SsoLoginQuery, SsoCallbackQuery}`; the PKCE helpers are re-exported (test
//! only) so the tests keep reaching them as
//! `routes::sso::{generate_code_verifier, generate_code_challenge}`. Behaviour
//! is unchanged — items moved verbatim.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
    Json,
};
use serde::Deserialize;
use utoipa::ToSchema;

use super::cookies::{
    build_portal_session_cookie, build_sso_state_cookie, extract_sso_state_cookie,
    sso_state_matches,
};
use super::errors::{
    invalid_redirect_uri_response, sso_callback_internal_error, sso_callback_pm_call_error,
};
use super::pm_client::{exchange_code_for_tokens, get_user_info};
use super::redirect::ensure_redirect_uri_allowed;
use super::sessions::{
    enforce_pending_sso_session_capacity, enforce_pending_sso_session_per_ip_cap,
    prune_expired_sso_sessions, MAX_PENDING_SSO_SESSIONS, MAX_PENDING_SSO_SESSIONS_PER_IP,
    PENDING_SSO_SESSION_TTL_MINUTES,
};
use super::{PendingSsoSession, SsoError};
use crate::extractors::auth::extract_session_cookie;
use crate::routes::inquiries::client_ip_bucket;
use crate::state::AppState;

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
    headers: axum::http::HeaderMap,
    Query(params): Query<SsoLoginQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // SECURITY (H1, round-9 audit): validate redirect_uri against allowlist
    // BEFORE storing it. Without this, /api/v1/sso/login?redirect_uri=https://evil.com
    // would persist an attacker-controlled URL to be served by the callback.
    if let Some(uri) = params.redirect_uri.as_deref() {
        if let Err(err) = ensure_redirect_uri_allowed(&state, uri) {
            // SECURITY: the rejection reason reflects the attacker-supplied
            // redirect input and underlying url-parse detail — log it
            // server-side and return only a generic message to the caller
            // (log-then-generic convention, see `invalid_redirect_uri_response`).
            return Err(invalid_redirect_uri_response(&err));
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
    // Spoof-resistant per-client bucket for this request (reuses the same
    // X-Forwarded-For keying as the anonymous-inquiry throttle). Used by the
    // per-IP cap below so one source's /login flood can only evict its own
    // pending sessions.
    let ip_bucket = client_ip_bucket(&headers, state.inquiry_trusted_proxy_hops);
    let mut sessions = state.sso_sessions.lock().await;
    prune_expired_sso_sessions(&mut sessions, chrono::Utc::now());
    // Per-IP fairness cap (defense against a single-source /login flood): the
    // global cap below evicts the globally-oldest sessions regardless of origin,
    // so without this a flood could evict other users' legitimate in-flight
    // sessions. Bound this bucket's footprint first so only its own oldest
    // entries are evicted to make room for the insert.
    enforce_pending_sso_session_per_ip_cap(
        &mut sessions,
        ip_bucket,
        MAX_PENDING_SSO_SESSIONS_PER_IP,
    );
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
            ip_bucket,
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

    // Retrieve and remove pending session.
    //
    // Durability note (finding
    // `code-review-reality-server-sso-pending-state-in-memory`): the pending
    // store is in-process (see `AppState::sso_sessions`). We reach here only
    // after the `sso_state` cookie matched `state`, i.e. this IS the browser
    // that started the flow — so an absent entry means the server-side state
    // was lost between the two legs: a reality-server restart, a callback
    // routed to a different instance (non-sticky LB), or TTL/capacity eviction.
    // The client response is deliberately the same generic `invalid_state` as a
    // genuinely-forged callback (do not disclose which), but we log the likely
    // operational cause server-side so this failure mode is diagnosable. The
    // flow degrades cleanly: the browser just restarts login.
    let pending_session = state
        .sso_sessions
        .lock()
        .await
        .remove(&session_id)
        .ok_or_else(|| {
            tracing::warn!(
                "SSO callback presented a browser-bound state with no matching pending \
                 session; the in-memory pending-SSO store was likely lost on restart or \
                 the callback hit a different instance (sticky routing required until the \
                 shared-store follow-up lands)"
            );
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
            // retryable 503, not a 400 — see `sso_callback_pm_call_error`.
            sso_callback_pm_call_error(
                e,
                "token_exchange_failed",
                "Could not complete sign-in with the identity provider",
            )
        })?;

    // Get user info from PM. Same sanitization: `get_user_info` wraps the raw
    // PM userinfo response body, which must not reach the client.
    let user_info = get_user_info(&state, &tokens.access_token)
        .await
        .map_err(|e| {
            // Graceful-fail: a PM outage during userinfo is likewise a 503.
            sso_callback_pm_call_error(
                e,
                "user_info_failed",
                "Could not retrieve your profile from the identity provider",
            )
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

// ==================== Helper Functions ====================

/// Generate PKCE code verifier (43-128 chars).
///
/// Uses OS CSPRNG directly — the verifier is the proof-of-possession secret
/// that makes PKCE effective against authorization-code interception attacks,
/// so it must be unpredictable even under adversarial timing.
///
/// Returns `Err` if the OS entropy source is unavailable rather than panicking
/// the worker — the caller surfaces this as a `503 Service Unavailable`.
pub(super) fn generate_code_verifier() -> Result<String, String> {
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
pub(super) fn generate_code_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(verifier.as_bytes());
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, hash)
}

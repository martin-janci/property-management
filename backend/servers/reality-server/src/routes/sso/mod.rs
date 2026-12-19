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

use crate::extractors::auth::{extract_session_cookie, extract_session_token};
use crate::routes::inquiries::client_ip_bucket;
use crate::state::AppState;

/// Role-mapping domain (PM <-> Reality Portal roles, derivation helpers, and
/// the `/api/v1/sso/roles` endpoint). Split out of this file for navigability;
/// the items below are re-exported so call sites and tests still reach them as
/// `routes::sso::{role_mapping, get_mapped_roles, derive_pm_roles}`.
mod roles;
pub(crate) use roles::derive_pm_roles;
pub use roles::{get_mapped_roles, role_mapping};

/// Cookie helpers (portal-session + `sso_state` browser-binding cookies). Split
/// out of this file for navigability; the items below are re-exported so call
/// sites and tests still reach them as `routes::sso::{...}`.
mod cookies;
use cookies::{
    build_portal_session_cookie, build_sso_state_cookie, extract_sso_state_cookie,
    sso_state_matches,
};

/// Pending PKCE SSO login-session store bounds (TTL sweep + capacity cap). Split
/// out of this file for navigability; the items below are re-exported so call
/// sites and tests still reach them as `routes::sso::{prune_expired_sso_sessions,
/// enforce_pending_sso_session_capacity, PENDING_SSO_SESSION_TTL_MINUTES,
/// MAX_PENDING_SSO_SESSIONS}`.
mod sessions;
use sessions::{
    enforce_pending_sso_session_capacity, enforce_pending_sso_session_per_ip_cap,
    prune_expired_sso_sessions, MAX_PENDING_SSO_SESSIONS, MAX_PENDING_SSO_SESSIONS_PER_IP,
    PENDING_SSO_SESSION_TTL_MINUTES,
};

/// SSO callback step-failure → sanitized client-response mapping (the shared
/// log-then-generic error policy for the callback and the mobile/exchange/sync
/// JSON handlers). Split out of this file for navigability; the helpers used by
/// handlers in this file are imported below, and the mobile handlers reach the
/// same policy via `super::errors` (`sso_callback_sanitized_error` is used only
/// there now); the internal `pm_call_failed_unreachable` classifier stays
/// module-private and its test reaches it via `errors::`.
mod errors;
use errors::{
    invalid_redirect_uri_response, sso_callback_internal_error, sso_callback_pm_call_error,
};

/// Open-redirect guard for the user-supplied `redirect_uri` (issue #820, P2).
/// Split out of this file for navigability; `ensure_redirect_uri_allowed` is
/// used by `sso_login`/`sso_callback` here, and its pure inner helper is reached
/// by the open-redirect tests as `routes::sso::redirect::check_redirect_uri_allowed`.
mod redirect;
use redirect::ensure_redirect_uri_allowed;

/// PM OAuth provider client — the outbound token-exchange / userinfo /
/// token-introspection calls plus the `OAuthTokens` / `TokenIntrospectionResponse`
/// response shapes. Split out of this file for navigability; `OAuthTokens` is
/// re-exported so `state.rs` keeps `crate::routes::sso::OAuthTokens`, the
/// handler-facing call helpers are imported below, and the DB-free
/// `introspect_pm_token_inner` core (and the `TokenIntrospectionResponse` it
/// returns) are reached by their tests via `routes::sso::pm_client::…`.
mod pm_client;
pub use pm_client::OAuthTokens;
use pm_client::{
    exchange_code_for_tokens, get_user_info, introspect_pm_token, introspect_pm_token_fresh,
};

/// Mobile deep-link SSO handlers (`/api/v1/sso/mobile/*`) and their request /
/// response types. Split out of this file for navigability; the handlers and
/// types are re-exported (including the utoipa `__path_*` items the OpenAPI
/// registration in `main.rs` resolves) so the router here, `main.rs`, and the
/// tests still reach them as `routes::sso::{create_mobile_sso_token,
/// validate_mobile_sso_token, CreateMobileSsoTokenRequest, MobileSsoTokenResponse,
/// ValidateMobileSsoTokenRequest, SessionResponse}`.
mod mobile;
pub use mobile::{
    __path_create_mobile_sso_token, __path_validate_mobile_sso_token, create_mobile_sso_token,
    validate_mobile_sso_token, CreateMobileSsoTokenRequest, MobileSsoTokenResponse,
    SessionResponse, ValidateMobileSsoTokenRequest,
};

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

// ==================== Session Management ====================

/// Map a [`SessionLookupError`] to the HTTP status the SSO session endpoints
/// (`get_session` / `refresh_session`) return.
///
/// Only a genuinely missing/expired session is a `401 Unauthorized`; a
/// backend/infrastructure failure (e.g. the database is transiently
/// unreachable) is a `500 Internal Server Error`. Previously both collapsed to
/// `401`, so a transient DB error reported every holder of a *valid* session as
/// unauthenticated and triggered a portal-wide re-authentication storm. The
/// underlying error is logged server-side; only the status reaches the client.
///
/// [`SessionLookupError`]: crate::state::SessionLookupError
fn session_lookup_status(err: &crate::state::SessionLookupError) -> StatusCode {
    match err {
        crate::state::SessionLookupError::NotFound => StatusCode::UNAUTHORIZED,
        crate::state::SessionLookupError::Backend(e) => {
            tracing::error!(error = %e, "SSO session lookup failed with a backend error");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

/// Get current session information.
#[utoipa::path(
    get,
    path = "/api/v1/sso/session",
    tag = "SSO",
    responses(
        (status = 200, description = "Session info", body = SessionInfo),
        (status = 401, description = "Not authenticated"),
        (status = 500, description = "Backend error (e.g. database unreachable) — retryable")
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
        .map_err(|e| session_lookup_status(&e))?;

    Ok(Json(session_info))
}

/// Refresh session with PM tokens.
#[utoipa::path(
    post,
    path = "/api/v1/sso/refresh",
    tag = "SSO",
    responses(
        (status = 200, description = "Session refreshed", body = SessionInfo),
        (status = 401, description = "Session expired or invalid"),
        (status = 500, description = "Backend error (e.g. database unreachable) — retryable")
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
        .map_err(|e| session_lookup_status(&e))?;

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
/// DURABILITY: these live in the in-process `AppState::sso_sessions` map,
/// which is not shared across instances nor durable across a restart — see
/// that field's doc for the sticky-routing requirement, the graceful
/// `invalid_state` degradation, and the deferred shared-store follow-up
/// (finding `code-review-reality-server-sso-pending-state-in-memory`).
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
    /// Spoof-resistant client-IP bucket of the request that minted this session
    /// (see `crate::routes::inquiries::client_ip_bucket`). Lets the per-IP cap
    /// (`enforce_pending_sso_session_per_ip_cap`) evict only a flooding source's
    /// own sessions, never another client's legitimate in-flight login.
    pub ip_bucket: uuid::Uuid,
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

// ==================== Story 96.3: SSO Token Exchange & Session Sync ====================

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
        (status = 400, description = "PM rejected the token introspection (bad/expired PM token)", body = SsoError),
        (status = 401, description = "PM token is inactive", body = SsoError),
        (status = 500, description = "Failed to create the user or session (internal)", body = SsoError),
        (status = 503, description = "Identity provider (PM) unreachable — retryable", body = SsoError)
    )
)]
pub async fn exchange_pm_token(
    State(state): State<AppState>,
    Json(request): Json<ExchangeTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    tracing::info!("Exchanging PM token for Reality Portal session");

    // Introspect PM token to validate and get user info. The introspection
    // error wraps the verbatim PM response body and must not reach the caller:
    // a PM outage is a retryable 503, a genuine rejection a sanitized 400, with
    // the raw error logged server-side only (see `sso_callback_pm_call_error`).
    let token_info = introspect_pm_token(&state, &request.pm_access_token)
        .await
        .map_err(|e| sso_callback_pm_call_error(e, "invalid_token", "Invalid or expired token"))?;

    if !token_info.active {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(SsoError::new("token_inactive", "PM token is not active")),
        ));
    }

    // Get user info from PM. Same sanitization: the raw PM userinfo body must
    // not reach the client.
    let user_info = get_user_info(&state, &request.pm_access_token)
        .await
        .map_err(|e| {
            sso_callback_pm_call_error(
                e,
                "user_info_failed",
                "Could not retrieve your profile from the identity provider",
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
        (status = 400, description = "PM rejected the token introspection (bad/expired PM token)", body = SsoError),
        (status = 401, description = "PM session expired / inactive", body = SsoError),
        (status = 500, description = "Portal session invalidation or persistence failed (internal)", body = SsoError),
        (status = 503, description = "Identity provider (PM) unreachable — retryable", body = SsoError)
    )
)]
pub async fn sync_session(
    State(state): State<AppState>,
    Json(request): Json<SyncSessionRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    tracing::info!("Syncing session between PM and Reality Portal");

    // Validate PM token is still active. The introspection error wraps the
    // verbatim PM response body and must not reach the caller: a PM outage is a
    // retryable 503, a genuine rejection a sanitized 400, with the raw error
    // logged server-side only (see `sso_callback_pm_call_error`).
    //
    // SECURITY: use the cache-evicting `introspect_pm_token_fresh` here, NOT the
    // plain cached `introspect_pm_token`. This endpoint's whole job is to
    // propagate a PM-side logout / revocation to the portal session; a stale
    // positive in the 60 s token-validation cache would otherwise make sync read
    // `active=true` for a token PM has already revoked, skip the invalidation
    // below, and leave the portal session live after sign-out. Forcing a fresh
    // introspection makes revocation take effect immediately
    // (`code-review-reality-server-sso-token-cache-no-invalidate`).
    let token_info = introspect_pm_token_fresh(&state, &request.pm_token)
        .await
        .map_err(|e| {
            sso_callback_pm_call_error(e, "pm_session_invalid", "PM session is invalid")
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

    // Get current user info. Same sanitization: the raw PM userinfo body must
    // not reach the client.
    let user_info = get_user_info(&state, &request.pm_token)
        .await
        .map_err(|e| {
            sso_callback_pm_call_error(
                e,
                "user_info_failed",
                "Could not retrieve your profile from the identity provider",
            )
        })?;

    // If portal session exists, refresh it; otherwise create new
    let (session_token, refreshed) = if let Some(portal_session) = &request.portal_session {
        match state.session_service.refresh_session(portal_session).await {
            Ok(_info) => (portal_session.clone(), true),
            // A transient backend/DB outage leaves the portal session's validity
            // UNKNOWN. Falling through to the mint path here would create a
            // DUPLICATE live session for a session that may well still be valid —
            // the exact "backend-outage-not-401" fail-safe that #4125 applied to
            // `get_session` / `refresh_session` (via `session_lookup_status`) but
            // never mirrored onto this sync path (code-review finding
            // `code-review-reality-server-sync-backend-err-dupe-session`). Fail
            // safe: surface the backend error as a retryable `500` and let the
            // client retry, instead of silently duplicating the session. The raw
            // error is logged server-side only (`sso_callback_internal_error`).
            Err(crate::state::SessionLookupError::Backend(e)) => {
                return Err(sso_callback_internal_error(
                    "session_refresh_failed",
                    "Could not synchronize your session at this time. Please try again.",
                    &e,
                ));
            }
            // A genuinely missing/expired portal session (`NotFound`) is the
            // normal "session rotated / expired" case — mint a new one.
            Err(crate::state::SessionLookupError::NotFound) => {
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

#[cfg(test)]
mod tests;

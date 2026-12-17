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
/// JSON handlers). Split out of this file for navigability; the three helpers
/// used by handlers in this file are re-exported so call sites still reach them
/// as `routes::sso::{sso_callback_sanitized_error, sso_callback_internal_error,
/// sso_callback_pm_call_error}`; the internal `pm_call_failed_unreachable`
/// classifier stays module-private and its test reaches it via `errors::`.
mod errors;
use errors::{
    invalid_redirect_uri_response, sso_callback_internal_error, sso_callback_pm_call_error,
    sso_callback_sanitized_error,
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
        (status = 400, description = "PM rejected the token introspection (bad/expired PM token)", body = SsoError),
        (status = 401, description = "PM token is inactive", body = SsoError),
        (status = 500, description = "Failed to create the user or SSO token (internal)", body = SsoError),
        (status = 503, description = "Identity provider (PM) unreachable — retryable", body = SsoError)
    )
)]
pub async fn create_mobile_sso_token(
    State(state): State<AppState>,
    Json(request): Json<CreateMobileSsoTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // Validate PM access token by introspecting it.
    //
    // SECURITY: the introspection error wraps the verbatim PM response body
    // (see `introspect_pm_token_inner`), which must never reach this
    // unauthenticated caller. A PM *outage* (connect refused / timeout) is a
    // retryable 503; a genuine rejection is a 400 — the raw error is logged
    // server-side only (log-then-generic, see `sso_callback_pm_call_error`).
    let token_info = introspect_pm_token(&state, &request.pm_access_token)
        .await
        .map_err(|e| sso_callback_pm_call_error(e, "invalid_token", "Invalid or expired token"))?;

    if !token_info.active {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(SsoError::new("token_inactive", "PM token is not active")),
        ));
    }

    // Get user info. Same sanitization: `get_user_info` wraps the raw PM
    // userinfo response body, which must not reach the client.
    let user_info = get_user_info(&state, &request.pm_access_token)
        .await
        .map_err(|e| {
            sso_callback_pm_call_error(
                e,
                "user_info_failed",
                "Could not retrieve your profile from the identity provider",
            )
        })?;

    // Create short-lived SSO token (5 minutes, one-time use)
    let sso_token = state
        .sso_token_service
        .create_mobile_token(&user_info, chrono::Duration::minutes(5))
        .await
        .map_err(|e| {
            sso_callback_internal_error(
                "token_create_failed",
                "Could not create SSO token at this time",
                &e,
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
        (status = 401, description = "Invalid or expired token", body = SsoError),
        (status = 500, description = "Failed to create the user or session (internal)", body = SsoError)
    )
)]
pub async fn validate_mobile_sso_token(
    State(state): State<AppState>,
    Json(request): Json<ValidateMobileSsoTokenRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<SsoError>)> {
    // Validate and consume SSO token (one-time use). A failure here means the
    // token is unknown / already-consumed / expired — a client error (401) —
    // but the underlying error is logged server-side and only the fixed generic
    // message is returned, never `e.to_string()` (log-then-generic convention).
    let user_info = state
        .sso_token_service
        .validate_and_consume_token(&request.sso_token)
        .await
        .map_err(|e| {
            sso_callback_sanitized_error(
                StatusCode::UNAUTHORIZED,
                "invalid_token",
                "Invalid or expired token",
                &e,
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

/// Parse a PM OAuth JSON response, or turn a non-2xx status into an error that
/// carries the response body.
///
/// Shared by [`exchange_code_for_tokens`] and [`get_user_info`] so the
/// "if not success, read the body into the error; else deserialize the JSON"
/// shape lives in exactly one place. The returned error wraps the verbatim PM
/// response body, so callers keep logging it server-side only and never surface
/// it to the client (log-then-generic convention, see `errors`).
async fn parse_pm_json_response<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
    failure_context: &str,
) -> Result<T, anyhow::Error> {
    if !response.status().is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!("{failure_context}: {error_text}"));
    }

    Ok(response.json().await?)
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

    parse_pm_json_response(response, "Token exchange failed").await
}

/// Get user info from PM OAuth server.
async fn get_user_info(state: &AppState, access_token: &str) -> Result<SsoUserInfo, anyhow::Error> {
    let response = state
        .pm_oauth_client
        .get(&state.config.pm_userinfo_url)
        .bearer_auth(access_token)
        .send()
        .await?;

    parse_pm_json_response(response, "Failed to get user info").await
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
        false,
    )
    .await
}

/// Introspect PM token, first EVICTING any cached validation for `token` so the
/// result reflects the authoritative live PM state (Epic 104.2 cache
/// invalidation).
///
/// SECURITY (code-review finding
/// `code-review-reality-server-sso-token-cache-no-invalidate`): the token
/// validation cache short-circuits introspection for up to its 60 s TTL. On a
/// revocation-propagation path — `sync_session`, whose entire job is to carry a
/// PM-side logout / token revocation through to the portal session — a stale
/// *positive* cache entry (`active=true` written before the token was revoked)
/// would hide the revocation for the rest of the TTL, so the sync would read
/// `active=true`, skip invalidation, and leave the portal session usable after
/// PM sign-out. Evicting the entry first forces a live introspection, so
/// revocation is observed immediately instead of up to a minute late. The cache
/// is then re-populated with the fresh verdict via the normal success path.
async fn introspect_pm_token_fresh(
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
        true,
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
    force_refresh: bool,
) -> Result<TokenIntrospectionResponse, anyhow::Error> {
    // Cache invalidation (code-review finding
    // `code-review-reality-server-sso-token-cache-no-invalidate`): callers on a
    // revocation-propagation path pass `force_refresh` to evict any stale entry
    // for this token BEFORE the cache read below, so a positive verdict cached
    // before the token was revoked can never short-circuit a live re-check. A
    // non-2xx introspection still returns an error without re-caching (the
    // negative-cache-poisoning guard below), so eviction on this path is
    // fail-safe: it can only drop a stale entry, never install a bad one.
    if force_refresh {
        token_cache.invalidate(token).await;
    }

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

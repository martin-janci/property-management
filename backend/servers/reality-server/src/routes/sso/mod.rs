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

#[cfg(test)]
mod tests;

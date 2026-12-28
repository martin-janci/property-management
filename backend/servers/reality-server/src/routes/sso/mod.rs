//! SSO routes for Reality Portal (Epic 10A-SSO).
//!
//! Implements OIDC consumer flow to authenticate users via Property Management OAuth provider.
//! Supports both web-based authorization code flow and mobile deep-link token flow.

use axum::{
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::state::AppState;

/// Role-mapping domain (PM <-> Reality Portal roles, derivation helpers, and
/// the `/api/v1/sso/roles` endpoint). Split out of this file for navigability;
/// the items below are re-exported so call sites and tests still reach them as
/// `routes::sso::{role_mapping, get_mapped_roles, derive_pm_roles}`.
mod roles;
pub(crate) use roles::derive_pm_roles;
pub use roles::{get_mapped_roles, role_mapping};

/// Cookie helpers (portal-session + `sso_state` browser-binding cookies). Split
/// out of this file for navigability; the handlers in `web` reach these via
/// `super::cookies`, and the browser-binding tests reach them (test only) as
/// `routes::sso::{build_portal_session_cookie, build_sso_state_cookie,
/// extract_sso_state_cookie, sso_state_matches}`.
mod cookies;
#[cfg(test)]
use cookies::{
    build_portal_session_cookie, build_sso_state_cookie, extract_sso_state_cookie,
    sso_state_matches,
};

/// Pending PKCE SSO login-session store bounds (TTL sweep + capacity cap). Split
/// out of this file for navigability; the `web::sso_login` handler reaches these
/// via `super::sessions` (`prune_expired_sso_sessions`,
/// `enforce_pending_sso_session_capacity`, `enforce_pending_sso_session_per_ip_cap`,
/// `PENDING_SSO_SESSION_TTL_MINUTES`, `MAX_PENDING_SSO_SESSIONS`,
/// `MAX_PENDING_SSO_SESSIONS_PER_IP`).
mod sessions;

/// SSO callback step-failure → sanitized client-response mapping (the shared
/// log-then-generic error policy for the callback and the mobile/exchange/sync
/// JSON handlers). Split out of this file for navigability; the handlers in
/// `web`/`exchange` reach the helpers via `super::errors`, the mobile handlers
/// via `super::errors` as well, and the no-leak tests reach the sanitizer /
/// classifier through `errors::` directly; the three handler-facing helpers are
/// also re-exported (test only) as `routes::sso::{invalid_redirect_uri_response,
/// sso_callback_internal_error, sso_callback_pm_call_error}`.
mod errors;
#[cfg(test)]
use errors::{
    invalid_redirect_uri_response, sso_callback_internal_error, sso_callback_pm_call_error,
};

/// Open-redirect guard for the user-supplied `redirect_uri` (issue #820, P2).
/// Split out of this file for navigability; `ensure_redirect_uri_allowed` is
/// reached by `web::{sso_login, sso_callback}` via `super::redirect`, and its
/// pure inner helper is reached by the open-redirect tests as
/// `routes::sso::redirect::check_redirect_uri_allowed`.
mod redirect;

/// PM OAuth provider client — the full PM-facing seam of the SSO flow: the PKCE
/// verifier/challenge helpers plus the outbound token-exchange / userinfo /
/// token-introspection calls and the `OAuthTokens` / `TokenIntrospectionResponse`
/// response shapes. Split out of this file for navigability; `OAuthTokens` is
/// re-exported so `state.rs` keeps `crate::routes::sso::OAuthTokens`, the
/// handler-facing call helpers and the PKCE helpers are reached by `web`/`exchange`
/// via `super::pm_client`, the PKCE helpers are also re-exported (test only) as
/// `routes::sso::{generate_code_verifier, generate_code_challenge}`, and the
/// DB-free `introspect_pm_token_inner` core (and the `TokenIntrospectionResponse`
/// it returns) are reached by their tests via `routes::sso::pm_client::…`.
mod pm_client;
pub use pm_client::OAuthTokens;
// Test-only surface: the PKCE helpers are reached by the SSO tests as
// `routes::sso::{generate_code_verifier, generate_code_challenge}`.
#[cfg(test)]
use pm_client::{generate_code_challenge, generate_code_verifier};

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

/// Web SSO flow (`/api/v1/sso/{login,callback,logout}`) handlers and their query
/// types. Split out of this file for navigability; the handlers and their utoipa
/// `__path_*` items are re-exported so the router here, `main.rs`, and the tests
/// still reach them as `routes::sso::{sso_login, sso_callback, sso_logout}`; the
/// callback query type is re-exported (test only) as
/// `routes::sso::SsoCallbackQuery`. (The PKCE verifier/challenge helpers used by
/// `sso_login` live with the rest of the PM OAuth seam in `pm_client`.)
mod web;
pub use web::{
    __path_sso_callback, __path_sso_login, __path_sso_logout, sso_callback, sso_login, sso_logout,
};
// Test-only surface: the callback query type is reached by the SSO tests as
// `routes::sso::SsoCallbackQuery`. `SsoLoginQuery` stays `pub` in `web` (its only
// consumer is `sso_login`'s own extractor signature), so it is not re-exported here.
#[cfg(test)]
use web::SsoCallbackQuery;

/// Portal-session read endpoints (`/api/v1/sso/{session,refresh}`) and the
/// `SessionLookupError` → HTTP-status policy. Split out of this file for
/// navigability; the handlers and their utoipa `__path_*` items are re-exported
/// so the router here, `main.rs`, and the tests still reach them as
/// `routes::sso::{get_session, refresh_session}`, and `session_lookup_status`
/// is re-exported (test only) as `routes::sso::session_lookup_status`.
mod session_mgmt;
#[cfg(test)]
use session_mgmt::session_lookup_status;
pub use session_mgmt::{__path_get_session, __path_refresh_session, get_session, refresh_session};

/// Story 96.3 — SSO token exchange & session sync (`/api/v1/sso/{exchange,sync}`)
/// handlers and their request/response types. Split out of this file for
/// navigability; the handlers are re-exported so the router here and the tests
/// still reach them as `routes::sso::{exchange_pm_token, sync_session}`, and the
/// request types plus `inactive_pm_token_response` are re-exported (test only)
/// as `routes::sso::{ExchangeTokenRequest, SyncSessionRequest,
/// inactive_pm_token_response}`.
mod exchange;
pub use exchange::{exchange_pm_token, sync_session};
// Test-only surface: `inactive_pm_token_response` and the two request types are
// reached by the SSO tests as `routes::sso::{inactive_pm_token_response,
// ExchangeTokenRequest, SyncSessionRequest}`. The response types stay `pub` in
// `exchange` (their only consumers are the handlers' own return positions), so
// they are not re-exported here.
#[cfg(test)]
use exchange::{inactive_pm_token_response, ExchangeTokenRequest, SyncSessionRequest};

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

#[cfg(test)]
mod tests;

//! Mobile deep-link SSO handlers (`/api/v1/sso/mobile/*`).
//!
//! The native apps can't run the browser authorization-code flow, so they
//! bootstrap a Reality Portal session from a PM access token in two legs:
//! [`create_mobile_sso_token`] introspects the caller's PM token and mints a
//! short-lived (5 min, one-time) SSO token carried over the `reality://sso`
//! deep link, and [`validate_mobile_sso_token`] consumes that token to create
//! the portal session. Both share the SSO log-then-generic error contract
//! (`super::errors`) so a PM-provider body or persistence detail never reaches
//! the unauthenticated caller.
//!
//! Split out of `sso/mod.rs` for navigability; the handlers and their
//! request/response types are re-exported from the parent module so the router,
//! the OpenAPI registration in `main.rs`, and the tests still reach them as
//! `routes::sso::{create_mobile_sso_token, validate_mobile_sso_token,
//! CreateMobileSsoTokenRequest, MobileSsoTokenResponse,
//! ValidateMobileSsoTokenRequest, SessionResponse}`. Behaviour is unchanged —
//! items moved verbatim.

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::errors::{
    sso_callback_internal_error, sso_callback_pm_call_error, sso_callback_sanitized_error,
};
use super::pm_client::{get_user_info, introspect_pm_token};
use super::{SsoError, SsoUserInfo};
use crate::state::AppState;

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
    // unauthenticated caller. A PM *outage* (connect refused / timeout, or a
    // 5xx/502/504 introspection response) is a retryable 503; only a genuine
    // rejection is a 400 — the raw error is logged server-side only
    // (log-then-generic, see `sso_callback_pm_call_error`). A transient outage
    // must NOT be conflated with an invalid token, or a client holding a VALID
    // token could be forced into a spurious re-login
    // (finding `code-review-reality-server-sso-outage-401-conflation`).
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
        expires_in: crate::state::PORTAL_SESSION_TTL_SECONDS as u64,
    }))
}

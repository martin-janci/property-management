//! Story 96.3 — SSO token exchange & session sync (`/api/v1/sso/{exchange,sync}`)
//! handlers, their request/response types, and the inactive-PM-token response
//! policy `sync_session` uses.
//!
//! Split out of `sso/mod.rs` for navigability; the handlers and their
//! request/response types are re-exported from the parent module so the router
//! and the tests still reach them as `routes::sso::{exchange_pm_token,
//! sync_session, ExchangeTokenRequest, ExchangeTokenResponse, SyncSessionRequest,
//! SyncSessionResponse}`, and `inactive_pm_token_response` is re-exported (test
//! only) so the tests keep reaching it as `routes::sso::inactive_pm_token_response`.
//! Behaviour is unchanged — items moved verbatim.

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::errors::{sso_callback_internal_error, sso_callback_pm_call_error};
use super::pm_client::{get_user_info, introspect_pm_token, introspect_pm_token_fresh};
use super::{derive_pm_roles, role_mapping, SsoError, SsoUserInfo};
use crate::state::AppState;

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
        expires_in: crate::state::PORTAL_SESSION_TTL_SECONDS as u64,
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
pub(super) fn inactive_pm_token_response(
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

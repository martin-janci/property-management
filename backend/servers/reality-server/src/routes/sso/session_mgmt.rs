//! Portal-session read endpoints (`/api/v1/sso/{session,refresh}`) and the
//! shared [`SessionLookupError`] → HTTP-status policy they use.
//!
//! Split out of `sso/mod.rs` for navigability; the handlers and their utoipa
//! `__path_*` items are re-exported from the parent module so the router,
//! `main.rs`, and the tests still reach them as `routes::sso::{get_session,
//! refresh_session}`, and `session_lookup_status` is re-exported (test only)
//! so the tests keep reaching it as `routes::sso::session_lookup_status`.
//! Behaviour is unchanged — items moved verbatim.
//!
//! [`SessionLookupError`]: crate::state::SessionLookupError

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};

use super::SessionInfo;
use crate::extractors::auth::extract_session_token;
use crate::state::AppState;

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
pub(super) fn session_lookup_status(err: &crate::state::SessionLookupError) -> StatusCode {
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

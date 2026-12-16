//! Admin endpoints for impersonation. Phase 5.
//!
//! Issuing a token sets a cookie / returns the opaque token; the frontend
//! shows a sticky banner whenever it sees the token. The token lives 15
//! minutes (see `admin_core::IMPERSONATION_TTL`).

use admin_core::{
    require_capability, AuditOutcome, AuditWriter, Capability, ImpersonationService,
    IssuedImpersonationToken, RequireCapability,
};
use api_core::AuthUser;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
    Extension, Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/active",
            get(list_active).layer(require_capability(Capability::UsersImpersonate)),
        )
        .route(
            "/start",
            post(start).layer(require_capability(Capability::UsersImpersonate)),
        )
        .route(
            "/{token_id}",
            delete(stop).layer(require_capability(Capability::UsersImpersonate)),
        )
}

// ====================================================================
// GET /admin/impersonation/active
// ====================================================================
//
// Lists active impersonation sessions — rows where `ended_at IS NULL` and
// `expires_at > NOW()`. Joins `users` twice to surface actor + target email
// for the dashboard UI. Capability: `UsersImpersonate` (closest existing
// cap — the codebase has no separate `ImpersonationRead`).

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ActiveImpersonationRow {
    pub id: Uuid,
    pub actor_user_id: Uuid,
    pub actor_email: String,
    pub target_user_id: Uuid,
    pub target_email: String,
    pub started_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// The capability key that justified the impersonation. The
    /// `impersonation_tokens` table has no free-form `reason` column, so we
    /// surface `justifying_capability` here under the same field name the
    /// dashboard expects.
    pub reason: String,
}

// M6 (round-5 security review): this handler runs against the raw pool
// (`&state.db`), which bypasses RLS. Defensible TODAY because
// `UsersImpersonate` is a platform-only capability and the dashboard
// intentionally needs cross-tenant visibility into every active
// impersonation token.
//
// Migrating to an `RlsConnection`-style extractor is BLOCKED on a
// platform-admin RLS context: all current extractors
// (`RlsConnection`, `SimpleRlsConnection`, `HostRlsConnection`) set
// `app.current_org_id` to a single tenant id, which would *incorrectly*
// filter the cross-tenant query above (a platform admin would only see
// impersonations involving users in their primary org). Introducing a
// "platform-scoped RLS context" (org_id NULL + super-admin flag) is a
// larger refactor — same gap that stopped the RLS migration pilot on
// `notification_preferences`. Deferred. Sibling handlers
// (`routes/admin/memberships.rs` merge-collisions, `routes/admin/audit.rs`)
// share the same pattern and the same deferral. If `UsersImpersonate`
// ever gets scoped per-org, revisit this immediately — at that point
// cross-tenant email leakage becomes a live concern.
async fn list_active(
    _cap: RequireCapability,
    auth: AuthUser,
    State(state): State<AppState>,
    Extension(audit): Extension<Arc<dyn AuditWriter>>,
    headers: HeaderMap,
) -> Result<Json<Vec<ActiveImpersonationRow>>, (StatusCode, String)> {
    let rows = sqlx::query_as::<_, ActiveImpersonationRow>(
        r#"
        SELECT t.id,
               t.actor_id          AS actor_user_id,
               actor.email         AS actor_email,
               t.target_user_id,
               target.email        AS target_email,
               t.issued_at         AS started_at,
               t.expires_at,
               t.justifying_capability AS reason
          FROM impersonation_tokens t
          JOIN users actor  ON actor.id  = t.actor_id
          JOIN users target ON target.id = t.target_user_id
         WHERE t.ended_at IS NULL
           AND t.expires_at > NOW()
         ORDER BY t.issued_at DESC
        "#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        // Never return the raw sqlx error (schema/constraint detail) to the client.
        tracing::error!(error = %e, "impersonation/active query failed");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list active impersonation sessions".to_string(),
        )
    })?;

    // Derive the client IP via the shared helper (first X-Forwarded-For hop,
    // truncated to the `audit_logs.ip_address` VARCHAR(45) width) — the same
    // idiom `start` and the other audited admin handlers use. Writing the raw
    // XFF chain here overflowed the column, so a long/spoofed chain silently
    // failed the audit INSERT and dropped the row.
    let ip = super::audit_ip_from_headers(&headers);
    let ua = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|h| h.to_str().ok());
    if let Err(e) = audit
        .record(
            Some(auth.user_id),
            Capability::UsersImpersonate,
            AuditOutcome::Allowed,
            Some("impersonation_active"),
            None,
            None,
            ip,
            ua,
        )
        .await
    {
        tracing::warn!(error = %e, "audit write for impersonation/active failed");
    }

    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
pub struct StartBody {
    pub target_user_id: Uuid,
    /// Free-form justification supplied by the operator. The frontend
    /// surface requires this for compliance; we plumb it into the audit
    /// payload so the audit trail records *why* impersonation was started
    /// (the `impersonation_tokens` table itself has no `reason` column —
    /// see `ActiveImpersonationRow::reason` for the existing capability-
    /// string substitute).
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StartResponse {
    pub token_id: Uuid,
    pub plain_token: String,
    pub expires_at: DateTime<Utc>,
    pub target_user_id: Uuid,
}

impl From<IssuedImpersonationToken> for StartResponse {
    fn from(t: IssuedImpersonationToken) -> Self {
        Self {
            token_id: t.record.id,
            plain_token: t.plain_token,
            expires_at: t.record.expires_at,
            target_user_id: t.record.target_user_id,
        }
    }
}

/// POST /admin/impersonation/start
///
/// `PgImpersonationService::start_impersonation` already writes a baseline
/// audit row (capability + token id + expiry). We additionally emit a
/// route-level audit row that carries the operator's free-form `reason` in
/// the hashed payload so the audit trail records *why* the session was
/// opened. Plumbing `reason` into the service's audit call would require a
/// trait-signature change in `admin-core`; emitting at the route layer is
/// strictly additive and stays within this file's scope.
async fn start(
    _cap: RequireCapability,
    auth: AuthUser,
    Extension(svc): Extension<Arc<dyn ImpersonationService>>,
    Extension(audit): Extension<Arc<dyn AuditWriter>>,
    headers: HeaderMap,
    Json(body): Json<StartBody>,
) -> Result<Json<StartResponse>, (StatusCode, String)> {
    if body.target_user_id == auth.user_id {
        return Err((
            StatusCode::BAD_REQUEST,
            "Cannot impersonate yourself".to_string(),
        ));
    }
    let issued = svc
        .start_impersonation(
            auth.user_id,
            body.target_user_id,
            Capability::UsersImpersonate,
        )
        .await
        .map_err(|e| {
            // The service error embeds the raw sqlx error (e.g. the FK
            // violation for an unknown target); log it, keep the body generic.
            tracing::warn!(error = %e, target_user_id = %body.target_user_id, "impersonation start failed");
            (
                StatusCode::BAD_REQUEST,
                "Could not start impersonation for that user".to_string(),
            )
        })?;

    let ip = super::audit_ip_from_headers(&headers);
    let ua = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|h| h.to_str().ok());
    let payload = serde_json::json!({
        "impersonation_token_id": issued.record.id,
        "target_user_id": body.target_user_id,
    });
    // The payload is only stored as a hash, so a reason placed inside it was
    // never readable in the audit trail; `record_with_reason` stores it
    // verbatim in `details.reason`.
    if let Err(e) = audit
        .record_with_reason(
            Some(auth.user_id),
            Capability::UsersImpersonate,
            AuditOutcome::Allowed,
            Some("impersonation_start"),
            Some(body.target_user_id),
            Some(&payload),
            body.reason.as_deref(),
            ip,
            ua,
        )
        .await
    {
        tracing::warn!(error = %e, "audit write for impersonation/start (reason) failed");
    }

    Ok(Json(issued.into()))
}

/// DELETE /admin/impersonation/:token_id
async fn stop(
    _cap: RequireCapability,
    auth: AuthUser,
    Extension(svc): Extension<Arc<dyn ImpersonationService>>,
    Path(token_id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    let ended = svc
        .end_impersonation(token_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, token_id = %token_id, "impersonation stop failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to end impersonation session".to_string(),
            )
        })?;
    if !ended {
        // Unknown id, already ended, or started by another operator (the
        // service only ends the caller's own sessions). 404 either way so the
        // existence of another operator's session is not disclosed.
        return Err((
            StatusCode::NOT_FOUND,
            "No active impersonation session of yours with that id".to_string(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

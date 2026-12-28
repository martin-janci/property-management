//! Dispute resolution routes (Epic 77).
//!
//! Provides API endpoints for filing, mediating, tracking, and enforcing
//! dispute resolutions between parties.

use api_core::extractors::{AuthUser, TenantAuthUser};
use axum::{
    extract::{Path, Query, State},
    http::{request::Parts, StatusCode},
    routing::{delete, get, patch, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use common::errors::ErrorResponse;
use db::models::{
    party_role, ActionItem, AddEvidence, CompleteActionItem, CreateActionItem, CreateEscalation,
    Dispute, DisputeActivity, DisputeEvidence, DisputeKpis, DisputeParty, DisputeQuery,
    DisputeResolution, DisputeStatistics, DisputeSummary, DisputeWithDetails, Escalation,
    FileDispute, MediationCase, MediationSession, PartyActionsDashboard, PartySubmission,
    ProposeResolution, RecordSessionNotes, ResolutionTerm, ResolutionVote, ResolutionWithVotes,
    ResolveDispute, ResolveEscalation, ScheduleSession, SessionAttendance, SubmitResponse,
    UpdateDisputeStatus, UpdateMediationNotes, VoteOnResolution,
};
use db::repositories::{DisputeChild, UpdateAttendanceData, UpdateSessionData};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::routes::pagination::clamp_limit;
use crate::state::AppState;

/// Create disputes router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Disputes (Story 77.1)
        .route("/", post(file_dispute))
        .route("/", get(list_disputes))
        .route("/statistics", get(get_statistics))
        .route("/kpis", get(get_kpis))
        .route("/{id}", get(get_dispute))
        .route("/{id}", patch(update_dispute_status))
        .route("/{id}", delete(withdraw_dispute))
        .route("/{id}/resolve", patch(resolve_dispute))
        .route("/{id}/mediation-notes", patch(update_mediation_notes))
        .route("/{id}/parties", get(list_parties))
        .route("/{id}/parties", post(add_party))
        .route("/{id}/evidence", get(list_evidence))
        .route("/{id}/evidence", post(add_evidence))
        .route("/{id}/evidence/{evidence_id}", delete(delete_evidence))
        .route("/{id}/activities", get(list_activities))
        // Mediation (Story 77.2)
        .route("/{id}/sessions", get(list_sessions))
        .route("/{id}/sessions", post(schedule_session))
        .route("/{id}/sessions/{session_id}", get(get_session))
        .route("/{id}/sessions/{session_id}", patch(update_session))
        .route("/{id}/sessions/{session_id}/cancel", post(cancel_session))
        .route(
            "/{id}/sessions/{session_id}/attendance",
            get(get_attendance),
        )
        .route(
            "/{id}/sessions/{session_id}/attendance/{party_id}",
            patch(update_attendance),
        )
        .route("/{id}/sessions/{session_id}/notes", post(record_notes))
        .route("/{id}/submissions", get(list_submissions))
        .route("/{id}/submissions", post(submit_response))
        .route("/{id}/mediation-case", get(get_mediation_case))
        // Resolution Tracking (Story 77.3)
        .route("/{id}/resolutions", get(list_resolutions))
        .route("/{id}/resolutions", post(propose_resolution))
        .route("/{id}/resolutions/{resolution_id}", get(get_resolution))
        .route(
            "/{id}/resolutions/{resolution_id}/vote",
            post(vote_on_resolution),
        )
        .route(
            "/{id}/resolutions/{resolution_id}/accept",
            post(accept_resolution),
        )
        .route(
            "/{id}/resolutions/{resolution_id}/implement",
            post(implement_resolution),
        )
        .route(
            "/{id}/resolutions/{resolution_id}/terms/{term_id}/complete",
            post(complete_resolution_term),
        )
        // Enforcement (Story 77.4)
        .route("/{id}/actions", get(list_action_items))
        .route("/{id}/actions", post(create_action_item))
        .route("/{id}/actions/{action_id}", get(get_action_item))
        .route("/{id}/actions/{action_id}", patch(update_action_item))
        .route(
            "/{id}/actions/{action_id}/complete",
            post(complete_action_item),
        )
        .route(
            "/{id}/actions/{action_id}/remind",
            post(send_action_reminder),
        )
        .route("/{id}/escalations", get(list_escalations))
        .route("/{id}/escalations", post(create_escalation))
        .route(
            "/{id}/escalations/{escalation_id}/resolve",
            post(resolve_escalation),
        )
        .route("/my-actions", get(get_my_actions))
        .route("/overdue-actions", get(list_overdue_actions))
}

// =============================================================================
// Shared helpers
// =============================================================================

/// The caller's organization, or 403 if absent.
///
/// Issue #2441: dispute sub-resource handlers must scope by the caller's
/// tenant (never a path- or body-supplied org) so they cannot cross tenants.
/// Handlers take `TenantAuthUser`, so `tenant_id` is the org from Host /
/// `X-Tenant-ID` validated against an active membership, and `role` is that
/// membership's role (login JWTs carry neither claim).
fn require_org(user: &AuthUser) -> Result<Uuid, (StatusCode, Json<ErrorResponse>)> {
    user.tenant_id.ok_or_else(|| {
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "No organization context")),
        )
    })
}

/// Resolve the organization for an org-scoped collection call.
///
/// The organization always comes from the caller's validated tenant
/// (`TenantAuthUser`: Host / `X-Tenant-ID`, else the JWT claim, with an active
/// membership). A client-supplied `organization_id` (query or body) is accepted only for
/// backwards compatibility and must match that tenant; a mismatch is rejected
/// with 403 so one org's members can never list, count or file disputes in
/// another org by swapping the id.
fn scoped_org(
    user: &AuthUser,
    requested: Option<Uuid>,
) -> Result<Uuid, (StatusCode, Json<ErrorResponse>)> {
    let org = require_org(user)?;
    match requested {
        Some(id) if id != org => Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "organization_id does not match the caller's organization",
            )),
        )),
        _ => Ok(org),
    }
}

/// [`TenantAuthUser`] for a collection handler that still accepts a legacy
/// client-supplied `organization_id`.
///
/// A `requested` org that differs from the org the request targets is
/// rejected with 403 before the membership lookup (see
/// [`TenantAuthUser::for_org`]), so a cross-org probe is refused cleanly and
/// never turns into a DB round trip or a 500. `scoped_org` still re-checks the
/// validated tenant afterwards.
async fn tenant_user_for_org(
    parts: &mut Parts,
    state: &AppState,
    requested: Option<Uuid>,
) -> Result<AuthUser, (StatusCode, Json<ErrorResponse>)> {
    TenantAuthUser::for_org(parts, state, requested)
        .await
        .map(|TenantAuthUser(user)| user)
        .map_err(|(status, msg)| {
            let code = match status {
                StatusCode::UNAUTHORIZED => "UNAUTHORIZED",
                StatusCode::FORBIDDEN => "FORBIDDEN",
                StatusCode::BAD_REQUEST => "BAD_REQUEST",
                _ => "INTERNAL_ERROR",
            };
            (status, Json(ErrorResponse::new(code, msg)))
        })
}

/// Map a repository error from an org-scoped sub-resource call to an HTTP
/// response. `NotFound` (dispute absent or owned by another org) becomes 404 so
/// the response is not a cross-tenant existence oracle; everything else is 500.
fn map_dispute_err(
    err: common::errors::AppError,
    log_ctx: &str,
) -> (StatusCode, Json<ErrorResponse>) {
    match err {
        common::errors::AppError::NotFound(_) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Dispute not found")),
        ),
        e => {
            tracing::error!("{}: {:?}", log_ctx, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", log_ctx)),
            )
        }
    }
}

/// Whether the caller holds a manager or admin role.
fn is_manager(user: &AuthUser) -> bool {
    user.role
        .as_ref()
        .is_some_and(|r| r.is_manager() || r.is_admin())
}

fn forbidden(msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::FORBIDDEN,
        Json(ErrorResponse::new("FORBIDDEN", msg)),
    )
}

/// Require a manager or admin role (same policy as `resolve_dispute`).
fn require_manager(user: &AuthUser) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    if is_manager(user) {
        Ok(())
    } else {
        Err(forbidden("Insufficient role"))
    }
}

/// Party roles the caller holds on the dispute (empty if not a party).
/// The dispute must already be verified to belong to `organization_id`.
async fn caller_party_roles(
    state: &AppState,
    user: &AuthUser,
    dispute_id: Uuid,
    organization_id: Uuid,
) -> Result<Vec<String>, (StatusCode, Json<ErrorResponse>)> {
    let parties = state
        .dispute_repo
        .list_parties(dispute_id, organization_id)
        .await
        .map_err(|e| map_dispute_err(e, "Failed to load dispute parties"))?;
    Ok(parties
        .into_iter()
        .filter(|p| p.user_id == user.user_id)
        .map(|p| p.role)
        .collect())
}

/// Whether the caller is a party (any role) to the dispute.
async fn is_dispute_party(
    state: &AppState,
    user: &AuthUser,
    dispute_id: Uuid,
    organization_id: Uuid,
) -> Result<bool, (StatusCode, Json<ErrorResponse>)> {
    Ok(
        !caller_party_roles(state, user, dispute_id, organization_id)
            .await?
            .is_empty(),
    )
}

/// Whether the caller is the dispute's mediator (a party with role `mediator`).
async fn is_dispute_mediator(
    state: &AppState,
    user: &AuthUser,
    dispute_id: Uuid,
    organization_id: Uuid,
) -> Result<bool, (StatusCode, Json<ErrorResponse>)> {
    Ok(caller_party_roles(state, user, dispute_id, organization_id)
        .await?
        .iter()
        .any(|r| r == party_role::MEDIATOR))
}

/// Org managers/admins or the dispute's mediator; everyone else 403.
async fn require_manager_or_mediator(
    state: &AppState,
    user: &AuthUser,
    dispute_id: Uuid,
    organization_id: Uuid,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    if is_manager(user) || is_dispute_mediator(state, user, dispute_id, organization_id).await? {
        Ok(())
    } else {
        Err(forbidden(
            "Only a manager or the dispute mediator may do this",
        ))
    }
}

/// Org managers/admins or any party to the dispute; everyone else 403.
async fn require_manager_or_party(
    state: &AppState,
    user: &AuthUser,
    dispute_id: Uuid,
    organization_id: Uuid,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    if is_manager(user) || is_dispute_party(state, user, dispute_id, organization_id).await? {
        Ok(())
    } else {
        Err(forbidden("User is not a party to this dispute"))
    }
}

/// A body-supplied user id (assignee, escalation target) must be an active
/// member of the caller's organization; otherwise 400 with `code`.
async fn require_active_member(
    state: &AppState,
    organization_id: Uuid,
    user_id: Uuid,
    code: &str,
    msg: &str,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let is_member = state
        .org_member_repo
        .is_member(organization_id, user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = ?e, "Failed to check org membership");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to check membership")),
            )
        })?;
    if is_member {
        Ok(())
    } else {
        Err((StatusCode::BAD_REQUEST, Json(ErrorResponse::new(code, msg))))
    }
}

/// Verify the dispute in the path belongs to the caller's JWT tenant and
/// return that organization. A dispute owned by another org is 404.
async fn guard_dispute(
    state: &AppState,
    user: &AuthUser,
    dispute_id: Uuid,
) -> Result<Uuid, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(user)?;
    state
        .dispute_repo
        .ensure_dispute_in_org(dispute_id, organization_id)
        .await
        .map_err(|e| map_dispute_err(e, "Failed to verify dispute"))?;
    Ok(organization_id)
}

/// Verify a dispute sub-resource (resolution, action item, escalation,
/// session) belongs to the dispute in the path, and that dispute to the
/// caller's JWT tenant. Any mismatch is 404 so foreign ids are not an oracle.
async fn guard_child(
    state: &AppState,
    user: &AuthUser,
    kind: DisputeChild,
    child_id: Uuid,
    dispute_id: Uuid,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(user)?;
    state
        .dispute_repo
        .ensure_child_in_dispute_in_org(kind, child_id, dispute_id, organization_id)
        .await
        .map_err(|e| match e {
            common::errors::AppError::NotFound(msg) => (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new("NOT_FOUND", msg)),
            ),
            e => {
                tracing::error!("Failed to verify dispute sub-resource: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to verify dispute sub-resource",
                    )),
                )
            }
        })
}

// =============================================================================
// Request/Response Types
// =============================================================================

/// Organization query parameter. Optional: the organization is taken from the
/// JWT tenant; when supplied it must match it (see [`scoped_org`]).
#[derive(Debug, Deserialize, IntoParams)]
pub struct OrgQuery {
    pub organization_id: Option<Uuid>,
}

/// Dispute KPI reporting window (`[window_start, window_end)`), keyed on filing
/// time. The organization is taken from the JWT tenant, never this query.
#[derive(Debug, Deserialize, IntoParams)]
pub struct KpisQuery {
    pub window_start: DateTime<Utc>,
    pub window_end: DateTime<Utc>,
}

/// File dispute request.
///
/// `organization_id` is optional (the JWT tenant is authoritative and a
/// mismatching id is rejected) and `filed_by` is always the caller, so neither
/// is required in the body. This previously flattened `FileDispute`, whose own
/// required `organization_id` / `filed_by` fields made every request fail
/// deserialization with 422.
#[derive(Debug, Deserialize)]
pub struct FileDisputeRequest {
    pub organization_id: Option<Uuid>,
    pub building_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    pub category: String,
    pub title: String,
    pub description: String,
    pub desired_resolution: Option<String>,
    #[serde(default)]
    pub respondent_ids: Vec<Uuid>,
}

/// List disputes query.
#[derive(Debug, Deserialize, IntoParams)]
pub struct ListDisputesQuery {
    /// Optional; must match the JWT tenant when supplied (see [`scoped_org`]).
    pub organization_id: Option<Uuid>,
    pub building_id: Option<Uuid>,
    pub category: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub filed_by: Option<Uuid>,
    pub assigned_to: Option<Uuid>,
    pub search: Option<String>,
    pub from_date: Option<DateTime<Utc>>,
    pub to_date: Option<DateTime<Utc>>,
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}

impl From<&ListDisputesQuery> for DisputeQuery {
    fn from(q: &ListDisputesQuery) -> Self {
        DisputeQuery {
            building_id: q.building_id,
            category: q.category.clone(),
            status: q.status.clone(),
            priority: q.priority.clone(),
            filed_by: q.filed_by,
            assigned_to: q.assigned_to,
            search: q.search.clone(),
            from_date: q.from_date,
            to_date: q.to_date,
            // Clamp at the handler boundary: an unbounded `?limit` is a
            // full-table-scan DoS and a negative one is a 500 from Postgres.
            limit: Some(clamp_limit(q.limit.map(i64::from), 50) as i32),
            offset: q.offset,
        }
    }
}

/// Add party request.
#[derive(Debug, Deserialize)]
pub struct AddPartyRequest {
    pub user_id: Uuid,
    pub role: String,
}

/// Add evidence request.
#[derive(Debug, Deserialize)]
pub struct AddEvidenceRequest {
    #[serde(flatten)]
    pub data: AddEvidence,
}

/// Update dispute status request.
#[derive(Debug, Deserialize)]
pub struct UpdateStatusRequest {
    pub status: String,
    pub reason: Option<String>,
}

/// Schedule session request.
///
/// `dispute_id` comes from the path and `mediator_id` from the JWT; any such
/// fields in the body are ignored (unknown fields are not rejected).
#[derive(Debug, Deserialize)]
pub struct ScheduleSessionRequest {
    pub session_type: String,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: Option<i32>,
    pub location: Option<String>,
    pub meeting_url: Option<String>,
    #[serde(default)]
    pub attendee_party_ids: Vec<Uuid>,
}

/// Update session request.
#[derive(Debug, Deserialize)]
pub struct UpdateSessionRequest {
    pub scheduled_at: Option<DateTime<Utc>>,
    pub duration_minutes: Option<i32>,
    pub location: Option<String>,
    pub meeting_url: Option<String>,
    pub status: Option<String>,
}

/// Update attendance request.
#[derive(Debug, Deserialize)]
pub struct UpdateAttendanceRequest {
    pub confirmed: Option<bool>,
    pub attended: Option<bool>,
    pub notes: Option<String>,
}

/// Record notes request.
#[derive(Debug, Deserialize)]
pub struct RecordNotesRequest {
    pub notes: String,
    pub outcome: Option<String>,
}

/// Submit response request.
#[derive(Debug, Deserialize)]
pub struct SubmitResponseRequest {
    pub submission_type: String,
    pub content: String,
    pub is_visible_to_all: bool,
}

/// Propose resolution request.
///
/// `dispute_id` comes from the path and `proposed_by` from the JWT; any such
/// fields in the body are ignored (unknown fields are not rejected).
#[derive(Debug, Deserialize)]
pub struct ProposeResolutionRequest {
    pub resolution_text: String,
    #[serde(default)]
    pub terms: Vec<ResolutionTerm>,
}

/// Vote on resolution request.
#[derive(Debug, Deserialize)]
pub struct VoteRequest {
    pub accepted: bool,
    pub comments: Option<String>,
}

/// Create action item request.
///
/// `dispute_id` comes from the path; a `dispute_id` in the body is ignored
/// (unknown fields are not rejected).
#[derive(Debug, Deserialize)]
pub struct CreateActionRequest {
    pub resolution_id: Option<Uuid>,
    pub resolution_term_id: Option<String>,
    pub assigned_to: Uuid,
    pub title: String,
    pub description: String,
    pub due_date: DateTime<Utc>,
}

/// Update action item request.
#[derive(Debug, Deserialize)]
pub struct UpdateActionRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub due_date: Option<DateTime<Utc>>,
    pub status: Option<String>,
}

/// Complete action request.
#[derive(Debug, Deserialize)]
pub struct CompleteActionRequest {
    pub completion_notes: Option<String>,
}

/// Create escalation request.
#[derive(Debug, Deserialize)]
pub struct CreateEscalationRequest {
    pub action_item_id: Option<Uuid>,
    pub reason: String,
    pub severity: String,
    pub escalated_to: Option<Uuid>,
}

/// Resolve escalation request.
#[derive(Debug, Deserialize)]
pub struct ResolveEscalationRequest {
    pub resolution_notes: String,
}

/// Resolve dispute request.
#[derive(Debug, Deserialize)]
pub struct ResolveDisputeRequest {
    pub resolution_notes: String,
}

/// Update mediation notes request.
#[derive(Debug, Deserialize)]
pub struct UpdateMediationNotesRequest {
    pub notes: String,
}

/// Pagination query.
#[derive(Debug, Deserialize, IntoParams)]
pub struct PaginationQuery {
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}

// =============================================================================
// Story 77.1: Dispute Filing
// =============================================================================

/// File a new dispute.
async fn file_dispute(
    State(state): State<AppState>,
    mut parts: Parts,
    Json(payload): Json<FileDisputeRequest>,
) -> Result<(StatusCode, Json<Dispute>), (StatusCode, Json<ErrorResponse>)> {
    let user = tenant_user_for_org(&mut parts, &state, payload.organization_id).await?;
    let organization_id = scoped_org(&user, payload.organization_id)?;
    let data = FileDispute {
        organization_id,
        building_id: payload.building_id,
        unit_id: payload.unit_id,
        category: payload.category,
        title: payload.title,
        description: payload.description,
        desired_resolution: payload.desired_resolution,
        respondent_ids: payload.respondent_ids,
        filed_by: user.user_id,
    };

    state
        .dispute_repo
        .file_dispute(organization_id, data)
        .await
        .map(|d| (StatusCode::CREATED, Json(d)))
        .map_err(|e| {
            tracing::error!("Failed to file dispute: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to file dispute")),
            )
        })
}

/// List disputes for an organization.
async fn list_disputes(
    State(state): State<AppState>,
    mut parts: Parts,
    Query(query): Query<ListDisputesQuery>,
) -> Result<Json<Vec<DisputeSummary>>, (StatusCode, Json<ErrorResponse>)> {
    let user = tenant_user_for_org(&mut parts, &state, query.organization_id).await?;
    let organization_id = scoped_org(&user, query.organization_id)?;
    state
        .dispute_repo
        .list(organization_id, (&query).into())
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list disputes: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to list disputes")),
            )
        })
}

/// Get dispute statistics.
async fn get_statistics(
    State(state): State<AppState>,
    mut parts: Parts,
    Query(query): Query<OrgQuery>,
) -> Result<Json<DisputeStatistics>, (StatusCode, Json<ErrorResponse>)> {
    let user = tenant_user_for_org(&mut parts, &state, query.organization_id).await?;
    let organization_id = scoped_org(&user, query.organization_id)?;
    state
        .dispute_repo
        .get_statistics(organization_id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to get statistics: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get statistics")),
            )
        })
}

/// Get dispute lifecycle KPIs (funnel + time-to-resolution) for a cohort.
///
/// Issue #2562 (follow-up to PR #2550 / #2533): exposes the SQL-backed
/// `DisputeRepository::get_dispute_kpis` — previously orphaned — through a thin
/// authenticated, org-scoped reporting endpoint. Like the other dispute
/// sub-resource handlers the organization is derived from the caller's JWT
/// tenant (never a query- or body-supplied org), so the KPIs cannot cross
/// tenants. This is a reporting query, not hot-path; callers should
/// cache/schedule it.
async fn get_kpis(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<KpisQuery>,
) -> Result<Json<DisputeKpis>, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;

    // Issue #2575: validate the reporting window before touching the repo.
    // `get_dispute_kpis` filters the cohort on `window_start <= filed_at <
    // window_end`, so an inverted or empty window (`window_start >=
    // window_end`) silently yields a degenerate zero-count `DisputeKpis` with
    // a 200 — a caller cannot distinguish "no disputes in window" from
    // "I inverted my bounds". Reject it up front, mirroring how the sibling
    // mutating handlers surface `VALIDATION_ERROR` (see `resolve_dispute` /
    // `update_mediation_notes`). Cheap guard, clearer contract.
    if query.window_start >= query.window_end {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ErrorResponse::new(
                "VALIDATION_ERROR",
                "window_start must be strictly before window_end",
            )),
        ));
    }

    state
        .dispute_repo
        .get_dispute_kpis(organization_id, query.window_start, query.window_end)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to get dispute KPIs: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get dispute KPIs")),
            )
        })
}

/// Get a specific dispute by ID.
///
/// Issue #760 / #834:
///   * The lookup is scoped to the caller's JWT tenant, so a dispute owned by
///     another org returns 404 (no cross-tenant IDOR).
///   * `mediation_notes` is confidential — it is only returned to a
///     manager/admin or the assigned mediator. For every other party it is
///     redacted to `None`, even though they may read the rest of the dispute.
async fn get_dispute(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<DisputeWithDetails>, (StatusCode, Json<ErrorResponse>)> {
    // Derive the org from the verified JWT so the read cannot cross tenants.
    let organization_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "No organization context")),
        )
    })?;

    let mut details = state
        .dispute_repo
        .find_by_id_with_details_for_org(id, organization_id)
        .await
        .map_err(|e| {
            tracing::error!("Failed to get dispute: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get dispute")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new("NOT_FOUND", "Dispute not found")),
            )
        })?;

    // Confidentiality gate for mediation_notes: visible to managers/admins and
    // the assigned mediator only. Writes are already restricted in
    // `update_mediation_notes`; without this read gate the notes leaked to any
    // org member that could read the dispute.
    let is_manager = user
        .role
        .as_ref()
        .is_some_and(|r| r.is_manager() || r.is_admin());

    if !is_manager && details.dispute.mediation_notes.is_some() {
        let is_mediator = state
            .dispute_repo
            .find_party_by_user(id, user.user_id)
            .await
            .map_err(|e| {
                tracing::error!("Failed to verify mediator access: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DB_ERROR", "Failed to get dispute")),
                )
            })?
            .is_some_and(|p| p.role == db::models::disputes::party_role::MEDIATOR);

        if !is_mediator {
            details.dispute.mediation_notes = None;
        }
    }

    Ok(Json(details))
}

/// Update dispute status — enforces the state machine.
///
/// Returns 422 Unprocessable Entity when the requested transition is not
/// permitted from the current status (`filed` → `under_review` → `resolved`).
async fn update_dispute_status(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateStatusRequest>,
) -> Result<Json<Dispute>, (StatusCode, Json<ErrorResponse>)> {
    if !user.role.as_ref().is_some_and(|r| r.is_manager()) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "Insufficient role")),
        ));
    }
    // Issue #520: derive org from the authenticated JWT, not from the request
    // body, so a caller cannot bypass the tenancy guard by supplying a
    // different org_id in the payload.
    let organization_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "No organization context")),
        )
    })?;
    let result = state
        .dispute_repo
        .update_status(UpdateDisputeStatus {
            dispute_id: id,
            organization_id,
            status: data.status,
            reason: data.reason,
            updated_by: user.user_id,
        })
        .await;
    match result {
        Ok(d) => Ok(Json(d)),
        Err(common::errors::AppError::BadRequest(msg)) => {
            tracing::warn!("Invalid dispute status transition: {}", msg);
            Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(ErrorResponse::new(
                    "INVALID_TRANSITION",
                    "Invalid status transition",
                )),
            ))
        }
        // Issue #520: a `NotFound` here can mean either "no such dispute"
        // or "dispute belongs to a different org" — surface both as 404
        // so the response shape is not an existence oracle for
        // cross-tenant probes.
        Err(common::errors::AppError::NotFound(_)) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Dispute not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to update dispute status: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to update dispute status",
                )),
            ))
        }
    }
}

/// Resolve a dispute — sets status to `resolved`, records `resolved_at` and `resolution_notes`.
///
/// Only managers or admins may call this endpoint.
/// Returns 422 Unprocessable Entity when the current dispute status does not permit a transition
/// to `resolved` (e.g. `filed`, already `resolved`, `withdrawn`, or `closed`).
async fn resolve_dispute(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<ResolveDisputeRequest>,
) -> Result<Json<Dispute>, (StatusCode, Json<ErrorResponse>)> {
    // RequireCapability is not used here: the mediator path in update_mediation_notes
    // already requires a DB lookup that cannot be expressed as a static capability,
    // and keeping both handlers consistent avoids a mixed RBAC pattern in the same
    // router.  The manual check below enforces the same policy.
    if !user
        .role
        .as_ref()
        .is_some_and(|r| r.is_manager() || r.is_admin())
    {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "Insufficient role")),
        ));
    }

    // Guard: resolution_notes must not be blank.
    if data.resolution_notes.trim().is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ErrorResponse::new(
                "VALIDATION_ERROR",
                "resolution_notes must not be empty",
            )),
        ));
    }

    // Require an organization context from the JWT so we can scope the UPDATE.
    let organization_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "No organization context")),
        )
    })?;

    let result = state
        .dispute_repo
        .resolve_dispute(ResolveDispute {
            dispute_id: id,
            resolution_notes: data.resolution_notes,
            resolved_by: user.user_id,
            organization_id,
        })
        .await;

    match result {
        Ok(dispute) => Ok(Json(dispute)),
        Err(common::errors::AppError::BadRequest(msg)) => {
            tracing::warn!("Invalid dispute resolve attempt: {}", msg);
            Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(ErrorResponse::new(
                    "INVALID_TRANSITION",
                    "Dispute cannot be resolved from its current status",
                )),
            ))
        }
        Err(common::errors::AppError::NotFound(msg)) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", msg.as_str())),
        )),
        Err(e) => {
            tracing::error!("Failed to resolve dispute: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to resolve dispute")),
            ))
        }
    }
}

/// Update mediation notes on a dispute.
///
/// Accessible by the assigned mediator or any manager/admin.
/// Does not change the dispute status.
async fn update_mediation_notes(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateMediationNotesRequest>,
) -> Result<Json<Dispute>, (StatusCode, Json<ErrorResponse>)> {
    // Guard: mediation notes must not be blank.
    if data.notes.trim().is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ErrorResponse::new(
                "VALIDATION_ERROR",
                "notes must not be empty",
            )),
        ));
    }

    // RequireCapability is not used here because access involves two distinct
    // paths: static role check (manager/admin) AND a dynamic DB lookup to
    // verify mediator-party membership.  Neither path can be expressed as a
    // single static capability constant, so the check is performed inline.
    let is_manager = user
        .role
        .as_ref()
        .is_some_and(|r| r.is_manager() || r.is_admin());

    if !is_manager {
        // Check whether the caller is the assigned mediator for this dispute.
        let party = state
            .dispute_repo
            .find_party_by_user(id, user.user_id)
            .await
            .map_err(|e| {
                tracing::error!("Failed to find party: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DB_ERROR", "Failed to verify access")),
                )
            })?;

        let is_mediator = party
            .as_ref()
            .is_some_and(|p| p.role == db::models::disputes::party_role::MEDIATOR);

        if !is_mediator {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "FORBIDDEN",
                    "Only the assigned mediator or a manager may update mediation notes",
                )),
            ));
        }
    }

    // Require an organization context from the JWT so we can scope the UPDATE.
    let organization_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "No organization context")),
        )
    })?;

    let result = state
        .dispute_repo
        .update_mediation_notes(UpdateMediationNotes {
            dispute_id: id,
            notes: data.notes,
            updated_by: user.user_id,
            organization_id,
        })
        .await;

    match result {
        Ok(dispute) => Ok(Json(dispute)),
        Err(common::errors::AppError::NotFound(msg)) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", msg.as_str())),
        )),
        Err(e) => {
            tracing::error!("Failed to update mediation notes: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to update mediation notes",
                )),
            ))
        }
    }
}

/// Withdraw a dispute.
///
/// Issue #760 / #834: the withdraw is scoped to the caller's JWT tenant, so a
/// dispute owned by another org returns 404 and is never mutated.
async fn withdraw_dispute(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new("FORBIDDEN", "No organization context")),
        )
    })?;

    match state
        .dispute_repo
        .withdraw(id, organization_id, user.user_id)
        .await
    {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(common::errors::AppError::NotFound(_)) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Dispute not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to withdraw dispute: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to withdraw dispute")),
            ))
        }
    }
}

/// List parties for a dispute.
///
/// Issue #2441: the party roster (`user_id` + `role` PII) is scoped to the
/// caller's JWT tenant. A `dispute_id` owned by another org returns 404 so a
/// caller cannot enumerate a foreign dispute's parties.
async fn list_parties(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<DisputeParty>>, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;
    match state.dispute_repo.list_parties(id, organization_id).await {
        Ok(parties) => Ok(Json(parties)),
        Err(e) => Err(map_dispute_err(e, "Failed to list parties")),
    }
}

/// Add a party to a dispute.
///
/// Issue #2441: the upsert is scoped to the caller's JWT tenant. A `dispute_id`
/// owned by another org returns 404 and is never mutated, so a caller cannot
/// inject or overwrite a party (e.g. a MEDIATOR role) on a foreign dispute.
async fn add_party(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<AddPartyRequest>,
) -> Result<(StatusCode, Json<DisputeParty>), (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;
    match state
        .dispute_repo
        .add_party(id, data.user_id, &data.role, organization_id)
        .await
    {
        Ok(party) => Ok((StatusCode::CREATED, Json(party))),
        Err(e) => Err(map_dispute_err(e, "Failed to add party")),
    }
}

/// List evidence for a dispute.
///
/// Issue #2441: evidence metadata (including the S3 `storage_url`) is scoped to
/// the caller's JWT tenant. A `dispute_id` owned by another org returns 404.
async fn list_evidence(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<DisputeEvidence>>, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;
    match state.dispute_repo.list_evidence(id, organization_id).await {
        Ok(evidence) => Ok(Json(evidence)),
        Err(e) => Err(map_dispute_err(e, "Failed to list evidence")),
    }
}

/// Add evidence to a dispute.
///
/// Issue #2483 (follow-up to #2441 / PR #2450, which org-scoped the other five
/// dispute sub-resource handlers but missed this one): the INSERT is scoped to
/// the caller's JWT tenant. A `dispute_id` owned by another org returns 404 and
/// is never mutated, so a caller cannot attach evidence to a foreign dispute by
/// guessing the `dispute_id`.
async fn add_evidence(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<AddEvidenceRequest>,
) -> Result<(StatusCode, Json<DisputeEvidence>), (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;
    let mut evidence = data.data;
    evidence.dispute_id = id;
    evidence.uploaded_by = user.user_id;

    state
        .dispute_repo
        .add_evidence(evidence, organization_id)
        .await
        .map(|e| (StatusCode::CREATED, Json(e)))
        .map_err(|e| map_dispute_err(e, "Failed to add evidence"))
}

/// Delete evidence from a dispute.
///
/// Issue #2441: the delete is scoped to the caller's JWT tenant via the parent
/// dispute. A `dispute_id`/`evidence_id` owned by another org matches nothing
/// and returns 404, so a caller cannot destroy a foreign org's evidence.
async fn delete_evidence(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, evidence_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;
    let deleted = state
        .dispute_repo
        .delete_evidence(id, evidence_id, organization_id)
        .await
        .map_err(|e| map_dispute_err(e, "Failed to delete evidence"))?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Evidence not found")),
        ))
    }
}

/// List activities for a dispute.
///
/// Issue #2441: the activity log is scoped to the caller's JWT tenant. A
/// `dispute_id` owned by another org returns 404.
async fn list_activities(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<Vec<DisputeActivity>>, (StatusCode, Json<ErrorResponse>)> {
    let organization_id = require_org(&user)?;
    match state
        .dispute_repo
        .list_activities(
            id,
            organization_id,
            clamp_limit(query.limit.map(i64::from), 50) as i32,
            query.offset.unwrap_or(0),
        )
        .await
    {
        Ok(activities) => Ok(Json(activities)),
        Err(e) => Err(map_dispute_err(e, "Failed to list activities")),
    }
}

// =============================================================================
// Story 77.2: Mediation Process
// =============================================================================

/// List mediation sessions for a dispute.
async fn list_sessions(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<MediationSession>>, (StatusCode, Json<ErrorResponse>)> {
    let org = guard_dispute(&state, &user, id).await?;
    require_manager_or_party(&state, &user, id, org).await?;
    state
        .dispute_repo
        .list_sessions(id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list sessions: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to list sessions")),
            )
        })
}

/// Schedule a new mediation session. Managers or the dispute mediator only.
async fn schedule_session(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<ScheduleSessionRequest>,
) -> Result<(StatusCode, Json<MediationSession>), (StatusCode, Json<ErrorResponse>)> {
    let org = guard_dispute(&state, &user, id).await?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    let session_data = ScheduleSession {
        dispute_id: id,
        mediator_id: user.user_id,
        session_type: data.session_type,
        scheduled_at: data.scheduled_at,
        duration_minutes: data.duration_minutes,
        location: data.location,
        meeting_url: data.meeting_url,
        attendee_party_ids: data.attendee_party_ids,
    };

    state
        .dispute_repo
        .schedule_session(session_data)
        .await
        .map(|s| (StatusCode::CREATED, Json(s)))
        .map_err(|e| {
            tracing::error!("Failed to schedule session: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to schedule session")),
            )
        })
}

/// Get a specific mediation session.
async fn get_session(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, session_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<MediationSession>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Session, session_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_party(&state, &user, id, org).await?;
    state
        .dispute_repo
        .find_session_by_id(id, session_id)
        .await
        .map_err(|e| {
            tracing::error!("Failed to get session: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get session")),
            )
        })?
        .map(Json)
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new("NOT_FOUND", "Session not found")),
            )
        })
}

/// Update a mediation session.
async fn update_session(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, session_id)): Path<(Uuid, Uuid)>,
    Json(data): Json<UpdateSessionRequest>,
) -> Result<Json<MediationSession>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Session, session_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    let update_data = UpdateSessionData {
        scheduled_at: data.scheduled_at,
        duration_minutes: data.duration_minutes,
        location: data.location,
        meeting_url: data.meeting_url,
        status: data.status,
    };
    state
        .dispute_repo
        .update_session(session_id, update_data)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to update session: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to update session")),
            )
        })
}

/// Cancel a mediation session.
async fn cancel_session(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, session_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<MediationSession>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Session, session_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    state
        .dispute_repo
        .cancel_session(session_id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to cancel session: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to cancel session")),
            )
        })
}

/// Get attendance for a session.
async fn get_attendance(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, session_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<SessionAttendance>>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Session, session_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_party(&state, &user, id, org).await?;
    state
        .dispute_repo
        .list_attendance(session_id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to get attendance: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get attendance")),
            )
        })
}

/// Update attendance for a party.
async fn update_attendance(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, session_id, party_id)): Path<(Uuid, Uuid, Uuid)>,
    Json(data): Json<UpdateAttendanceRequest>,
) -> Result<Json<SessionAttendance>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Session, session_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    let update_data = UpdateAttendanceData {
        confirmed: data.confirmed,
        attended: data.attended,
        notes: data.notes,
    };
    state
        .dispute_repo
        .update_attendance(session_id, party_id, update_data)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to update attendance: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to update attendance",
                )),
            )
        })
}

/// Record notes for a session.
async fn record_notes(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, session_id)): Path<(Uuid, Uuid)>,
    Json(data): Json<RecordNotesRequest>,
) -> Result<Json<MediationSession>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Session, session_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    state
        .dispute_repo
        .record_session_notes(RecordSessionNotes {
            session_id,
            notes: data.notes,
            outcome: data.outcome,
        })
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to record notes: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to record notes")),
            )
        })
}

/// List submissions for a dispute.
async fn list_submissions(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<PartySubmission>>, (StatusCode, Json<ErrorResponse>)> {
    guard_dispute(&state, &user, id).await?;
    state
        .dispute_repo
        .list_submissions(id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list submissions: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to list submissions")),
            )
        })
}

/// Submit a response.
async fn submit_response(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<SubmitResponseRequest>,
) -> Result<(StatusCode, Json<PartySubmission>), (StatusCode, Json<ErrorResponse>)> {
    guard_dispute(&state, &user, id).await?;
    // Get user's party ID for this dispute
    let party = state
        .dispute_repo
        .find_party_by_user(id, user.user_id)
        .await
        .map_err(|e| {
            tracing::error!("Failed to find party: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to find party")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "FORBIDDEN",
                    "User is not a party to this dispute",
                )),
            )
        })?;

    state
        .dispute_repo
        .submit_response(SubmitResponse {
            dispute_id: id,
            party_id: party.id,
            submission_type: data.submission_type,
            content: data.content,
            is_visible_to_all: data.is_visible_to_all,
        })
        .await
        .map(|s| (StatusCode::CREATED, Json(s)))
        .map_err(|e| {
            tracing::error!("Failed to submit response: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to submit response")),
            )
        })
}

/// Get mediation case with all sessions and submissions.
async fn get_mediation_case(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<MediationCase>, (StatusCode, Json<ErrorResponse>)> {
    let org = guard_dispute(&state, &user, id).await?;
    require_manager_or_party(&state, &user, id, org).await?;
    match state.dispute_repo.get_mediation_case(id).await {
        Ok(Some(case)) => Ok(Json(case)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Mediation case not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to get mediation case: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get mediation case",
                )),
            ))
        }
    }
}

// =============================================================================
// Story 77.3: Resolution Tracking
// =============================================================================

/// List resolutions for a dispute.
async fn list_resolutions(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<DisputeResolution>>, (StatusCode, Json<ErrorResponse>)> {
    guard_dispute(&state, &user, id).await?;
    state
        .dispute_repo
        .list_resolutions(id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list resolutions: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to list resolutions")),
            )
        })
}

/// Propose a resolution.
async fn propose_resolution(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<ProposeResolutionRequest>,
) -> Result<(StatusCode, Json<DisputeResolution>), (StatusCode, Json<ErrorResponse>)> {
    guard_dispute(&state, &user, id).await?;
    let proposal = ProposeResolution {
        dispute_id: id,
        proposed_by: user.user_id,
        resolution_text: data.resolution_text,
        terms: data.terms,
    };

    state
        .dispute_repo
        .propose_resolution(proposal)
        .await
        .map(|r| (StatusCode::CREATED, Json(r)))
        .map_err(|e| {
            tracing::error!("Failed to propose resolution: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to propose resolution",
                )),
            )
        })
}

/// Get a resolution with votes.
async fn get_resolution(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, resolution_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ResolutionWithVotes>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Resolution, resolution_id, id).await?;
    match state
        .dispute_repo
        .get_resolution_with_votes(resolution_id)
        .await
    {
        Ok(Some(resolution)) => Ok(Json(resolution)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Resolution not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to get resolution: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get resolution")),
            ))
        }
    }
}

/// Vote on a resolution.
async fn vote_on_resolution(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, resolution_id)): Path<(Uuid, Uuid)>,
    Json(data): Json<VoteRequest>,
) -> Result<Json<ResolutionVote>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::Resolution, resolution_id, id).await?;
    // Get user's party ID for this dispute
    let party = state
        .dispute_repo
        .find_party_by_user(id, user.user_id)
        .await
        .map_err(|e| {
            tracing::error!("Failed to find party: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to find party")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "FORBIDDEN",
                    "User is not a party to this dispute",
                )),
            )
        })?;

    state
        .dispute_repo
        .vote_on_resolution(VoteOnResolution {
            resolution_id,
            party_id: party.id,
            accepted: data.accepted,
            comments: data.comments,
        })
        .await
        .map(Json)
        .map_err(|e| match e {
            common::errors::AppError::Conflict(msg) => (
                StatusCode::CONFLICT,
                Json(ErrorResponse::new("VOTING_CLOSED", &msg)),
            ),
            e => {
                tracing::error!("Failed to vote on resolution: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to vote on resolution",
                    )),
                )
            }
        })
}

/// Accept a resolution (all parties agreed). Manager/admin only.
async fn accept_resolution(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, resolution_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<DisputeResolution>, (StatusCode, Json<ErrorResponse>)> {
    require_manager(&user)?;
    guard_child(&state, &user, DisputeChild::Resolution, resolution_id, id).await?;
    state
        .dispute_repo
        .accept_resolution(resolution_id, user.user_id)
        .await
        .map(Json)
        .map_err(|e| match e {
            common::errors::AppError::Conflict(msg) => (
                StatusCode::CONFLICT,
                Json(ErrorResponse::new("INVALID_TRANSITION", &msg)),
            ),
            e => {
                tracing::error!("Failed to accept resolution: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to accept resolution",
                    )),
                )
            }
        })
}

/// Mark a resolution as implemented. Manager/admin only.
async fn implement_resolution(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, resolution_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<DisputeResolution>, (StatusCode, Json<ErrorResponse>)> {
    require_manager(&user)?;
    guard_child(&state, &user, DisputeChild::Resolution, resolution_id, id).await?;
    state
        .dispute_repo
        .implement_resolution(resolution_id, user.user_id)
        .await
        .map(Json)
        .map_err(|e| match e {
            common::errors::AppError::Conflict(msg) => (
                StatusCode::CONFLICT,
                Json(ErrorResponse::new("INVALID_TRANSITION", &msg)),
            ),
            e => {
                tracing::error!("Failed to implement resolution: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to implement resolution",
                    )),
                )
            }
        })
}

/// Mark one resolution term as fulfilled.
///
/// Allowed for managers, the dispute mediator, and the party the term names
/// as responsible. Only terms of an `accepted` / `implemented` resolution can
/// be completed (409 otherwise); repeating the call is a no-op.
async fn complete_resolution_term(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, resolution_id, term_id)): Path<(Uuid, Uuid, String)>,
) -> Result<Json<DisputeResolution>, (StatusCode, Json<ErrorResponse>)> {
    let org = guard_dispute(&state, &user, id).await?;
    guard_child(&state, &user, DisputeChild::Resolution, resolution_id, id).await?;

    let not_found = |msg: &str| {
        (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", msg)),
        )
    };
    let resolution = state
        .dispute_repo
        .get_resolution_with_votes(resolution_id)
        .await
        .map_err(|e| map_dispute_err(e, "Failed to load resolution"))?
        .ok_or_else(|| not_found("Resolution not found"))?
        .resolution;
    let term = resolution
        .terms
        .0
        .iter()
        .find(|t| t.id == term_id)
        .ok_or_else(|| not_found("Resolution term not found"))?;

    let privileged = is_manager(&user) || is_dispute_mediator(&state, &user, id, org).await?;
    if !privileged {
        let party = state
            .dispute_repo
            .find_party_by_user(id, user.user_id)
            .await
            .map_err(|e| map_dispute_err(e, "Failed to verify dispute party"))?;
        let responsible = matches!(
            (party, term.responsible_party_id),
            (Some(p), Some(rp)) if p.id == rp
        );
        if !responsible {
            return Err(forbidden(
                "Only a manager, the mediator or the responsible party may complete this term",
            ));
        }
    }

    state
        .dispute_repo
        .complete_resolution_term(resolution_id, &term_id, user.user_id)
        .await
        .map(Json)
        .map_err(|e| match e {
            common::errors::AppError::Conflict(msg) => (
                StatusCode::CONFLICT,
                Json(ErrorResponse::new("RESOLUTION_NOT_ACCEPTED", &msg)),
            ),
            common::errors::AppError::NotFound(msg) => not_found(&msg),
            e => {
                tracing::error!("Failed to complete resolution term: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to complete resolution term",
                    )),
                )
            }
        })
}

// =============================================================================
// Story 77.4: Resolution Enforcement
// =============================================================================

/// List action items for a dispute.
async fn list_action_items(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<ActionItem>>, (StatusCode, Json<ErrorResponse>)> {
    guard_dispute(&state, &user, id).await?;
    state
        .dispute_repo
        .list_action_items(id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list action items: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to list action items",
                )),
            )
        })
}

/// Create an action item. Managers or the dispute mediator only; the
/// assignee must be an active member of the caller's org.
async fn create_action_item(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<CreateActionRequest>,
) -> Result<(StatusCode, Json<ActionItem>), (StatusCode, Json<ErrorResponse>)> {
    let org = guard_dispute(&state, &user, id).await?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    // A linked resolution must belong to this same dispute.
    if let Some(resolution_id) = data.resolution_id {
        guard_child(&state, &user, DisputeChild::Resolution, resolution_id, id).await?;
    }
    require_active_member(
        &state,
        org,
        data.assigned_to,
        "INVALID_ASSIGNEE",
        "assigned_to must be an active member of the organization",
    )
    .await?;
    let action = CreateActionItem {
        dispute_id: id,
        resolution_id: data.resolution_id,
        resolution_term_id: data.resolution_term_id,
        assigned_to: data.assigned_to,
        title: data.title,
        description: data.description,
        due_date: data.due_date,
    };

    state
        .dispute_repo
        .create_action_item(action)
        .await
        .map(|a| (StatusCode::CREATED, Json(a)))
        .map_err(|e| {
            tracing::error!("Failed to create action item: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to create action item",
                )),
            )
        })
}

/// Get an action item.
async fn get_action_item(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, action_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ActionItem>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::ActionItem, action_id, id).await?;
    match state.dispute_repo.find_action_item(action_id).await {
        Ok(Some(item)) => Ok(Json(item)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Action item not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to get action item: {:?}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get action item")),
            ))
        }
    }
}

/// Update an action item.
async fn update_action_item(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, action_id)): Path<(Uuid, Uuid)>,
    Json(data): Json<UpdateActionRequest>,
) -> Result<Json<ActionItem>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::ActionItem, action_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    state
        .dispute_repo
        .update_action_item(
            action_id,
            data.title,
            data.description,
            data.due_date,
            data.status,
        )
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to update action item: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to update action item",
                )),
            )
        })
}

/// Complete an action item. Managers, the dispute mediator, or the assignee.
async fn complete_action_item(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, action_id)): Path<(Uuid, Uuid)>,
    Json(data): Json<CompleteActionRequest>,
) -> Result<Json<ActionItem>, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::ActionItem, action_id, id).await?;
    let org = require_org(&user)?;
    // Managers and the mediator may complete any item; otherwise only its assignee.
    if !is_manager(&user) && !is_dispute_mediator(&state, &user, id, org).await? {
        let item = state
            .dispute_repo
            .find_action_item(action_id)
            .await
            .map_err(|e| map_dispute_err(e, "Failed to load action item"))?
            .ok_or_else(|| {
                (
                    StatusCode::NOT_FOUND,
                    Json(ErrorResponse::new("NOT_FOUND", "Action item not found")),
                )
            })?;
        if item.assigned_to != user.user_id {
            return Err(forbidden(
                "Only a manager, the mediator or the assignee may complete this item",
            ));
        }
    }
    state
        .dispute_repo
        .complete_action_item(CompleteActionItem {
            action_item_id: action_id,
            completion_notes: data.completion_notes,
        })
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to complete action item: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to complete action item",
                )),
            )
        })
}

/// Send a reminder for an action item.
async fn send_action_reminder(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, action_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, (StatusCode, Json<ErrorResponse>)> {
    guard_child(&state, &user, DisputeChild::ActionItem, action_id, id).await?;
    let org = require_org(&user)?;
    require_manager_or_mediator(&state, &user, id, org).await?;
    state
        .dispute_repo
        .send_action_reminder(action_id)
        .await
        .map(|_| StatusCode::NO_CONTENT)
        .map_err(|e| {
            tracing::error!("Failed to send reminder: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to send reminder")),
            )
        })
}

/// List escalations for a dispute.
async fn list_escalations(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Escalation>>, (StatusCode, Json<ErrorResponse>)> {
    guard_dispute(&state, &user, id).await?;
    state
        .dispute_repo
        .list_escalations(id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list escalations: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to list escalations")),
            )
        })
}

/// Create an escalation. Managers or any dispute party (incl. the mediator).
async fn create_escalation(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(data): Json<CreateEscalationRequest>,
) -> Result<(StatusCode, Json<Escalation>), (StatusCode, Json<ErrorResponse>)> {
    let org = guard_dispute(&state, &user, id).await?;
    require_manager_or_party(&state, &user, id, org).await?;
    // A linked action item must belong to this same dispute (the repo also
    // flips that action item's status to `escalated`).
    if let Some(action_item_id) = data.action_item_id {
        guard_child(&state, &user, DisputeChild::ActionItem, action_item_id, id).await?;
    }
    if let Some(escalated_to) = data.escalated_to {
        require_active_member(
            &state,
            org,
            escalated_to,
            "INVALID_ESCALATION_TARGET",
            "escalated_to must be an active member of the organization",
        )
        .await?;
    }
    state
        .dispute_repo
        .create_escalation(CreateEscalation {
            dispute_id: id,
            action_item_id: data.action_item_id,
            escalated_by: user.user_id,
            escalated_to: data.escalated_to,
            reason: data.reason,
            severity: data.severity,
        })
        .await
        .map(|e| (StatusCode::CREATED, Json(e)))
        .map_err(|e| {
            tracing::error!("Failed to create escalation: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to create escalation",
                )),
            )
        })
}

/// Resolve an escalation. Manager/admin only.
async fn resolve_escalation(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((id, escalation_id)): Path<(Uuid, Uuid)>,
    Json(data): Json<ResolveEscalationRequest>,
) -> Result<Json<Escalation>, (StatusCode, Json<ErrorResponse>)> {
    require_manager(&user)?;
    guard_child(&state, &user, DisputeChild::Escalation, escalation_id, id).await?;
    state
        .dispute_repo
        .resolve_escalation(ResolveEscalation {
            escalation_id,
            resolution_notes: data.resolution_notes,
        })
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to resolve escalation: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to resolve escalation",
                )),
            )
        })
}

/// Get action items for the current user.
async fn get_my_actions(
    State(state): State<AppState>,
    mut parts: Parts,
    Query(query): Query<OrgQuery>,
) -> Result<Json<PartyActionsDashboard>, (StatusCode, Json<ErrorResponse>)> {
    let user = tenant_user_for_org(&mut parts, &state, query.organization_id).await?;
    let organization_id = scoped_org(&user, query.organization_id)?;
    state
        .dispute_repo
        .get_party_actions(organization_id, user.user_id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to get my actions: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get my actions")),
            )
        })
}

/// List overdue action items.
async fn list_overdue_actions(
    State(state): State<AppState>,
    mut parts: Parts,
    Query(query): Query<OrgQuery>,
) -> Result<Json<Vec<ActionItem>>, (StatusCode, Json<ErrorResponse>)> {
    let user = tenant_user_for_org(&mut parts, &state, query.organization_id).await?;
    let organization_id = scoped_org(&user, query.organization_id)?;
    state
        .dispute_repo
        .list_overdue_actions(organization_id)
        .await
        .map(Json)
        .map_err(|e| {
            tracing::error!("Failed to list overdue actions: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to list overdue actions",
                )),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression (code-review api-handlers-list-limit-unclamped): the
    /// `ListDisputesQuery -> DisputeQuery` conversion feeding `list_disputes`
    /// must clamp a client-supplied `?limit` at the handler boundary before it
    /// reaches the repository's `LIMIT $n`. A hostile `?limit=1000000` must
    /// collapse to `MAX_PAGE_LIMIT` (unbounded full-table scan DoS), and a
    /// non-positive `?limit` must floor to 1 (Postgres rejects a negative LIMIT
    /// with a 500).
    #[test]
    fn list_disputes_query_clamps_hostile_limit() {
        use crate::routes::pagination::MAX_PAGE_LIMIT;
        let cap = MAX_PAGE_LIMIT as i32;

        let make = |limit: Option<i32>| ListDisputesQuery {
            organization_id: None,
            building_id: None,
            category: None,
            status: None,
            priority: None,
            filed_by: None,
            assigned_to: None,
            search: None,
            from_date: None,
            to_date: None,
            limit,
            offset: None,
        };

        assert_eq!(DisputeQuery::from(&make(Some(1_000_000))).limit, Some(cap));
        assert_eq!(DisputeQuery::from(&make(Some(i32::MAX))).limit, Some(cap));
        assert_eq!(DisputeQuery::from(&make(Some(-1))).limit, Some(1));
    }
}

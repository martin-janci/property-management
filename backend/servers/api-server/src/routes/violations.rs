//! Violation Tracking & Enforcement routes for Epic 142.

use crate::state::AppState;
use api_core::extractors::{AuthUser, TenantAuthUser};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
    Json, Router,
};
use common::errors::ErrorResponse;
use db::models::violations::{
    AppealQuery, CreateCommunityRule, CreateEnforcementAction, CreateViolation,
    CreateViolationAppeal, CreateViolationComment, CreateViolationEvidence, EnforcementQuery,
    RecordFinePayment, UpdateCommunityRule, UpdateEnforcementAction, UpdateViolation,
    UpdateViolationAppeal, Violation, ViolationQuery, ViolationStatus,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

type ApiResult<T> = Result<T, (StatusCode, Json<ErrorResponse>)>;

fn internal_error(msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse::internal_error(msg)),
    )
}

fn not_found_error(msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::NOT_FOUND, Json(ErrorResponse::not_found(msg)))
}

fn forbidden_error(msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::FORBIDDEN, Json(ErrorResponse::forbidden(msg)))
}

/// Map a repository error from an org-scoped mutation to an HTTP error.
///
/// Every mutation here keys its `UPDATE/DELETE ... WHERE id = $1 AND
/// organization_id = $2` (or an equivalent ownership guard) on the caller's
/// `org_id`, so a target belonging to another tenant — or one that genuinely
/// does not exist — affects no rows, which sqlx surfaces as
/// [`sqlx::Error::RowNotFound`]. That MUST become a `404`: a foreign-org id has
/// to be indistinguishable from a missing one (so it cannot be probed) and the
/// mutation must never leak as a `500`. Any other error is a real internal
/// failure. (Cross-tenant IDOR finding
/// `code-review-api-handlers-violations-no-xtenant-idor-tests`; mirrors the
/// `RowNotFound => not_found` mapping already used by `add_evidence` /
/// `add_comment`.)
fn map_mutation_err(
    not_found_msg: &str,
    internal_ctx: &str,
    e: sqlx::Error,
) -> (StatusCode, Json<ErrorResponse>) {
    match e {
        sqlx::Error::RowNotFound => not_found_error(not_found_msg),
        other => internal_error(&format!("{internal_ctx}: {other}")),
    }
}

/// Manager-level authorization gate for privileged violation mutations.
///
/// Issuing a violation, issuing a fine / enforcement action, recording a fine
/// payment, managing community rules, assigning a violation, and deciding an
/// appeal are all staff operations. Before this gate every such mutation was
/// reachable by *any* authenticated tenant member — tenant membership
/// (a non-null `tenant_id`) was the only check — so an ordinary Resident /
/// Tenant could fine other residents, or approve the appeal of their own fine.
///
/// [`TenantRole::is_manager`] covers SuperAdmin / PlatformAdmin / OrgAdmin /
/// Manager / TechnicalManager; every role below (Owner, Tenant, Resident,
/// Guest, …) is rejected with 403. Self-service actions a resident legitimately
/// performs — filing an appeal (`create_appeal`) and commenting (`add_comment`)
/// — are intentionally NOT gated here.
///
/// Handlers take `TenantAuthUser`, so `user.role` is the caller's membership
/// role in the request's org (login JWTs carry no role claim).
fn require_manager(user: &AuthUser) -> ApiResult<()> {
    if user.role.map(|r| r.is_manager()).unwrap_or(false) {
        Ok(())
    } else {
        Err(forbidden_error(
            "Manager role required to perform this operation",
        ))
    }
}

/// Whether the caller is violation staff (manager-level role in the request's
/// org). Mirrors the predicate in [`require_manager`].
fn is_staff(user: &AuthUser) -> bool {
    user.role.map(|r| r.is_manager()).unwrap_or(false)
}

fn bad_request_error(code: &str, msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse::new(code, msg)))
}

fn conflict_error(code: &str, msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (StatusCode::CONFLICT, Json(ErrorResponse::new(code, msg)))
}

/// Create the violations router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Community rules
        .route("/rules", get(list_rules).post(create_rule))
        .route(
            "/rules/{rule_id}",
            get(get_rule).put(update_rule).delete(delete_rule),
        )
        // Violations
        .route("/", get(list_violations).post(create_violation))
        .route("/{violation_id}", get(get_violation).put(update_violation))
        .route("/{violation_id}/assign", post(assign_violation))
        // Evidence
        .route(
            "/{violation_id}/evidence",
            get(list_evidence).post(add_evidence),
        )
        .route(
            "/{violation_id}/evidence/{evidence_id}",
            delete(delete_evidence),
        )
        // Enforcement actions
        .route(
            "/{violation_id}/actions",
            get(list_actions).post(create_action),
        )
        .route(
            "/{violation_id}/actions/{action_id}",
            get(get_action).put(update_action),
        )
        .route(
            "/{violation_id}/actions/{action_id}/send",
            post(mark_action_sent),
        )
        .route(
            "/{violation_id}/actions/{action_id}/payments",
            get(list_payments).post(record_payment),
        )
        // Appeals
        .route("/{violation_id}/appeals", post(create_appeal))
        .route("/appeals", get(list_appeals))
        .route("/appeals/{appeal_id}", get(get_appeal).put(update_appeal))
        .route("/appeals/{appeal_id}/decide", post(decide_appeal))
        // Comments
        .route(
            "/{violation_id}/comments",
            get(list_comments).post(add_comment),
        )
        // Dashboard & Reports
        .route("/dashboard", get(get_dashboard))
        .route("/history", get(get_violator_history))
        .route("/statistics", get(get_statistics))
}

// =============================================================================
// COMMUNITY RULES
// =============================================================================

async fn create_rule(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CreateCommunityRule>,
) -> ApiResult<Json<db::models::violations::CommunityRule>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .create_rule(org_id, req, user.user_id)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to create rule: {}", e)))
}

async fn get_rule(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(rule_id): Path<Uuid>,
) -> ApiResult<Json<db::models::violations::CommunityRule>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_rule_for_org(rule_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to get rule: {}", e)))?
        .ok_or_else(|| not_found_error("Rule not found"))
        .map(Json)
}

#[derive(Debug, Deserialize)]
struct ListRulesQuery {
    building_id: Option<Uuid>,
    active_only: Option<bool>,
}

async fn list_rules(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<ListRulesQuery>,
) -> ApiResult<Json<Vec<db::models::violations::CommunityRule>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .list_rules(
            org_id,
            query.building_id,
            query.active_only.unwrap_or(false),
        )
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list rules: {}", e)))
}

async fn update_rule(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(rule_id): Path<Uuid>,
    Json(req): Json<UpdateCommunityRule>,
) -> ApiResult<Json<db::models::violations::CommunityRule>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .update_rule(rule_id, org_id, req)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Rule not found", "Failed to update rule", e))
}

async fn delete_rule(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(rule_id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    let deleted = state
        .violation_repo
        .delete_rule(rule_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to delete rule: {}", e)))?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found_error("Rule not found"))
    }
}

// =============================================================================
// VIOLATIONS
// =============================================================================

async fn create_violation(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CreateViolation>,
) -> ApiResult<Json<db::models::violations::Violation>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .create_violation(org_id, req, user.user_id)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to create violation: {}", e)))
}

async fn get_violation(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
) -> ApiResult<Json<db::models::violations::Violation>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_violation_for_org(violation_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to get violation: {}", e)))?
        .ok_or_else(|| not_found_error("Violation not found"))
        .map(Json)
}

async fn list_violations(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<ViolationQuery>,
) -> ApiResult<Json<Vec<db::models::violations::ViolationSummary>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .list_violation_summaries(org_id, query)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list violations: {}", e)))
}

async fn update_violation(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Json(req): Json<UpdateViolation>,
) -> ApiResult<Json<db::models::violations::Violation>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .update_violation(violation_id, org_id, req)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Violation not found", "Failed to update violation", e))
}

#[derive(Debug, Deserialize)]
struct AssignRequest {
    assigned_to: Uuid,
}

async fn assign_violation(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Json(req): Json<AssignRequest>,
) -> ApiResult<Json<db::models::violations::Violation>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    // Org-scoped existence check FIRST. A violation that belongs to another
    // tenant — or one that genuinely doesn't exist — must surface as 404, the
    // same as every other by-id handler here. Running this before the assignee
    // gate below prevents leaking a foreign violation's existence via the
    // assignee 403 (cross-tenant IDOR, same class as the read handlers).
    if state
        .violation_repo
        .get_violation_for_org(violation_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to load violation: {}", e)))?
        .is_none()
    {
        return Err(not_found_error("Violation not found"));
    }

    // A violation may only be assigned to a user who belongs to the manager's
    // own organization. Without this check a manager could set `assigned_to` to
    // any user UUID, including users outside their org.
    let assignee_is_member = state
        .org_member_repo
        .is_member(org_id, req.assigned_to)
        .await
        .map_err(|e| internal_error(&format!("Failed to check assignee org membership: {}", e)))?;
    if !assignee_is_member {
        return Err(forbidden_error(
            "Cannot assign a violation to a user outside your organization",
        ));
    }

    state
        .violation_repo
        .assign_violation(violation_id, org_id, req.assigned_to)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Violation not found", "Failed to assign violation", e))
}

// =============================================================================
// EVIDENCE
// =============================================================================

async fn add_evidence(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Json(req): Json<CreateViolationEvidence>,
) -> ApiResult<Json<db::models::violations::ViolationEvidence>> {
    // Attaching evidence to a violation is a privileged staff action, gated the
    // same as `delete_evidence`. Previously only tenant *membership* (a non-null
    // `tenant_id`) was required, so any Resident could attach evidence to any
    // violation in their org (gh-issue-3164). Evidence is enforcement record,
    // not a self-service surface like appeals/comments.
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    // A client-supplied `storage_path` must lie inside the caller's own org
    // storage namespace (`{org_id}/…`, the shape `/documents/upload-url` mints
    // via `integrations::generate_storage_key`), with no `..` traversal.
    // Otherwise any member could attach another tenant's object (or a
    // `messages/…` attachment) as "evidence" and later fetch it — the same
    // bucket-wide IDOR guarded for documents in #2320. 400 on violation.
    if let Some(path) = req.storage_path.as_deref() {
        crate::routes::documents::core::validate_file_key_org_scope(path, org_id).map_err(
            |_| {
                (
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse::new(
                        "INVALID_STORAGE_PATH",
                        "storage_path must reference an object uploaded for this organization",
                    )),
                )
            },
        )?;
    }

    state
        .violation_repo
        .add_evidence(violation_id, org_id, req, user.user_id)
        .await
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => not_found_error("Violation not found"),
            _ => internal_error(&format!("Failed to add evidence: {}", e)),
        })
        .map(Json)
}

async fn list_evidence(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
) -> ApiResult<Json<Vec<db::models::violations::ViolationEvidence>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .list_evidence(violation_id, org_id)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list evidence: {}", e)))
}

async fn delete_evidence(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((_violation_id, evidence_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    let deleted = state
        .violation_repo
        .delete_evidence(evidence_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to delete evidence: {}", e)))?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found_error("Evidence not found"))
    }
}

// =============================================================================
// ENFORCEMENT ACTIONS
// =============================================================================

async fn create_action(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Json(req): Json<CreateEnforcementAction>,
) -> ApiResult<Json<db::models::violations::EnforcementAction>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    if req.fine_amount.is_some_and(|amount| amount < Decimal::ZERO) {
        return Err(bad_request_error(
            "INVALID_AMOUNT",
            "fine_amount must not be negative",
        ));
    }

    state
        .violation_repo
        .create_enforcement_action(violation_id, org_id, req, user.user_id)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Violation not found", "Failed to create action", e))
}

async fn get_action(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((_violation_id, action_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<db::models::violations::EnforcementAction>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_enforcement_action_for_org(action_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to get action: {}", e)))?
        .ok_or_else(|| not_found_error("Action not found"))
        .map(Json)
}

async fn list_actions(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Query(mut query): Query<EnforcementQuery>,
) -> ApiResult<Json<Vec<db::models::violations::EnforcementAction>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;
    query.violation_id = Some(violation_id);

    state
        .violation_repo
        .list_enforcement_actions(org_id, query)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list actions: {}", e)))
}

async fn update_action(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((_violation_id, action_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<UpdateEnforcementAction>,
) -> ApiResult<Json<db::models::violations::EnforcementAction>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .update_enforcement_action(action_id, org_id, req)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Action not found", "Failed to update action", e))
}

#[derive(Debug, Deserialize)]
struct SendNoticeRequest {
    method: String,
}

async fn mark_action_sent(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((_violation_id, action_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<SendNoticeRequest>,
) -> ApiResult<Json<db::models::violations::EnforcementAction>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .mark_action_sent(action_id, org_id, &req.method)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Action not found", "Failed to mark action sent", e))
}

async fn record_payment(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((_violation_id, action_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<RecordFinePayment>,
) -> ApiResult<Json<db::models::violations::FinePayment>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    // A zero or negative "payment" would silently reduce `paid_amount` (and can
    // un-pay a settled fine), so only strictly positive amounts are accepted.
    if req.amount <= Decimal::ZERO {
        return Err(bad_request_error(
            "INVALID_AMOUNT",
            "Payment amount must be greater than zero",
        ));
    }

    state
        .violation_repo
        .record_payment(action_id, org_id, req, user.user_id)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Action not found", "Failed to record payment", e))
}

async fn list_payments(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path((_violation_id, action_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Vec<db::models::violations::FinePayment>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .list_payments(action_id, org_id)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list payments: {}", e)))
}

// =============================================================================
// APPEALS
// =============================================================================

async fn create_appeal(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Json(req): Json<CreateViolationAppeal>,
) -> ApiResult<Json<db::models::violations::ViolationAppeal>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    // A closed violation cannot be re-opened by filing an appeal against it:
    // `create_appeal` flips the violation to `disputed`, which would silently
    // undo a `resolved` / `dismissed` outcome.
    let violation: Violation = state
        .violation_repo
        .get_violation_for_org(violation_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to get violation: {}", e)))?
        .ok_or_else(|| not_found_error("Violation not found"))?;
    if matches!(
        violation.status,
        ViolationStatus::Resolved | ViolationStatus::Dismissed
    ) {
        return Err(conflict_error(
            "VIOLATION_CLOSED",
            "A resolved or dismissed violation cannot be appealed",
        ));
    }

    state
        .violation_repo
        .create_appeal(violation_id, org_id, req, user.user_id)
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Violation not found", "Failed to create appeal", e))
}

async fn get_appeal(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(appeal_id): Path<Uuid>,
) -> ApiResult<Json<db::models::violations::ViolationAppeal>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_appeal_for_org(appeal_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to get appeal: {}", e)))?
        .ok_or_else(|| not_found_error("Appeal not found"))
        .map(Json)
}

async fn list_appeals(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<AppealQuery>,
) -> ApiResult<Json<Vec<db::models::violations::ViolationAppeal>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .list_appeals(org_id, query)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list appeals: {}", e)))
}

async fn update_appeal(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(appeal_id): Path<Uuid>,
    Json(req): Json<UpdateViolationAppeal>,
) -> ApiResult<Json<db::models::violations::ViolationAppeal>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .update_appeal(appeal_id, org_id, req, Some(user.user_id))
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Appeal not found", "Failed to update appeal", e))
}

#[derive(Debug, Deserialize)]
struct DecideAppealRequest {
    approved: bool,
    decision: String,
    fine_adjustment: Option<Decimal>,
}

async fn decide_appeal(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(appeal_id): Path<Uuid>,
    Json(req): Json<DecideAppealRequest>,
) -> ApiResult<Json<db::models::violations::ViolationAppeal>> {
    require_manager(&user)?;

    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    if req.fine_adjustment.is_some_and(|adj| adj < Decimal::ZERO) {
        return Err(bad_request_error(
            "INVALID_AMOUNT",
            "fine_adjustment must not be negative",
        ));
    }

    // An appeal can be decided once. Deciding it again would re-apply the fine
    // reduction and flip an already dismissed/confirmed violation back and
    // forth. The repository re-checks under a row lock; this pre-check only
    // turns the common case into a clear 409 instead of a 404.
    let appeal = state
        .violation_repo
        .get_appeal_for_org(appeal_id, org_id)
        .await
        .map_err(|e| internal_error(&format!("Failed to get appeal: {}", e)))?
        .ok_or_else(|| not_found_error("Appeal not found"))?;
    if matches!(
        appeal.status,
        db::models::violations::AppealStatus::Approved
            | db::models::violations::AppealStatus::Denied
            | db::models::violations::AppealStatus::Withdrawn
    ) {
        return Err(conflict_error(
            "APPEAL_ALREADY_DECIDED",
            "This appeal has already been decided or withdrawn",
        ));
    }

    state
        .violation_repo
        .decide_appeal(
            appeal_id,
            org_id,
            req.approved,
            &req.decision,
            req.fine_adjustment,
            user.user_id,
        )
        .await
        .map(Json)
        .map_err(|e| map_mutation_err("Appeal not found", "Failed to decide appeal", e))
}

// =============================================================================
// COMMENTS
// =============================================================================

async fn add_comment(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Json(mut req): Json<CreateViolationComment>,
) -> ApiResult<Json<db::models::violations::ViolationComment>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    // Internal notes are staff-only (see `list_comments`); a non-staff author
    // can neither read nor write them, so the flag is dropped rather than
    // letting them create a comment they could never see again.
    if !is_staff(&user) {
        req.is_internal = Some(false);
    }

    state
        .violation_repo
        .add_comment(violation_id, org_id, req, user.user_id)
        .await
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => not_found_error("Violation not found"),
            _ => internal_error(&format!("Failed to add comment: {}", e)),
        })
        .map(Json)
}

#[derive(Debug, Deserialize)]
struct ListCommentsQuery {
    include_internal: Option<bool>,
}

async fn list_comments(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(violation_id): Path<Uuid>,
    Query(query): Query<ListCommentsQuery>,
) -> ApiResult<Json<Vec<db::models::violations::ViolationComment>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    // Internal notes are staff-only. Even if the caller passes
    // `?include_internal=true`, only manager-level roles (and platform admins)
    // may actually see `is_internal` comments — a non-privileged role's request
    // is silently downgraded to public-only (privilege-leak fix, issue #2944).
    let may_see_internal =
        user.is_platform_admin() || user.role.map(|r| r.is_manager()).unwrap_or(false);
    let include_internal = query.include_internal.unwrap_or(false) && may_see_internal;

    state
        .violation_repo
        .list_comments(violation_id, org_id, include_internal)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to list comments: {}", e)))
}

// =============================================================================
// DASHBOARD & REPORTS
// =============================================================================

async fn get_dashboard(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
) -> ApiResult<Json<db::models::violations::ViolationDashboard>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_dashboard(org_id)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to get dashboard: {}", e)))
}

#[derive(Debug, Deserialize)]
struct ViolatorHistoryQuery {
    violator_id: Option<Uuid>,
    unit_id: Option<Uuid>,
}

async fn get_violator_history(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<ViolatorHistoryQuery>,
) -> ApiResult<Json<db::models::violations::ViolatorHistory>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_violator_history(org_id, query.violator_id, query.unit_id)
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to get violator history: {}", e)))
}

#[derive(Debug, Deserialize)]
struct StatisticsQuery {
    building_id: Option<Uuid>,
    period_type: Option<String>,
}

async fn get_statistics(
    State(state): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<StatisticsQuery>,
) -> ApiResult<Json<Option<db::models::violations::ViolationStatistics>>> {
    let org_id = user
        .tenant_id
        .ok_or_else(|| forbidden_error("No organization context"))?;

    state
        .violation_repo
        .get_statistics(
            org_id,
            query.building_id,
            &query.period_type.unwrap_or_else(|| "monthly".to_string()),
        )
        .await
        .map(Json)
        .map_err(|e| internal_error(&format!("Failed to get statistics: {}", e)))
}

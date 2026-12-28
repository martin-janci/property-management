//! Workflow Automation routes (Epic 38).
//!
//! Routes for automation rules, templates, and execution logs.
//!
//! # Auth model (SECURITY)
//!
//! Every handler in this module that reads or mutates tenant-scoped state
//! requires a verified `RequestPrincipal` (bearer JWT + host-resolved
//! tenant). The historical `extract_tenant_context` helper deserialized a
//! client-supplied `X-Tenant-Context` JSON header with no JWT verification
//! — any unauthenticated caller could forge tenancy. PR #335 closed that
//! bypass on `create_rule` / `create_from_template`; this file extends the
//! same fix to the rest of the handlers, which previously took NO auth
//! extractor at all and were reachable with zero credentials (audit gap
//! against PR #332 + #335).
//!
//! Tenant scoping is now enforced at the repository layer: per-rule
//! operations call `*_for_org(id, org_id)` variants so cross-tenant IDOR
//! is closed (mirrors `WorkflowRepository::find_by_id_for_org` from PR
//! #322's workflow-IDOR fix). 404 — not 403 — is returned on a miss so
//! callers cannot enumerate IDs by status code.

use api_core::extractors::principal::RequestPrincipal;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use common::errors::ErrorResponse;
use db::models::{
    AutomationExecutionFilter, AutomationExecutionList, AutomationExecutionStats,
    CreateAutomationRule, CreateRuleFromTemplate, UpdateAutomationRule, WorkflowAutomationLog,
    WorkflowAutomationRule, WorkflowAutomationTemplate,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::routes::pagination::clamp_limit;
use crate::services::automation_engine::{validate_rule, AutomationEngine, RunSummary};
use crate::state::AppState;

fn invalid_rule(message: String) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse::new("INVALID_RULE", message)),
    )
}

/// Recompute `next_run_at` after a rule changed. Failures are logged: the
/// worker schedules a rule with a NULL `next_run_at` on its next pass anyway.
async fn rescheduled(state: &AppState, rule: WorkflowAutomationRule) -> WorkflowAutomationRule {
    let engine = AutomationEngine::from_state(state);
    if let Err(e) = engine.reschedule(&rule).await {
        tracing::warn!(rule_id = %rule.id, error = %e, "Failed to reschedule automation rule");
        return rule;
    }
    match engine.find_rule(rule.id, rule.organization_id).await {
        Ok(Some(fresh)) => fresh,
        _ => rule,
    }
}

// ============================================================================
// Helper Functions
// ============================================================================
//
// SECURITY: The previous `extract_tenant_context` helper deserialized the
// client-supplied `X-Tenant-Context` JSON header directly into a
// `TenantContext`. No JWT verification — any unauthenticated caller could
// forge tenancy. That helper has been deleted; every handler now goes
// through `RequestPrincipal` (verified bearer JWT + host-resolved tenant).

type ApiResult<T> = Result<T, (StatusCode, Json<ErrorResponse>)>;

/// Pull the effective tenant id off a verified principal, or surface a 401.
///
/// Mirrors the pattern from `routes/board_meetings.rs::require_tenant`. A
/// non-platform principal is rejected by the extractor itself if there is
/// no resolved tenant, so this only fires for platform principals reaching
/// a tenant-scoped endpoint without a host-resolved tenant — that's still
/// the correct surface: "tenant context required".
fn require_tenant_id(principal: &RequestPrincipal) -> ApiResult<Uuid> {
    principal.effective_org.ok_or_else(|| {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new(
                "UNAUTHORIZED",
                "Organization context required",
            )),
        )
    })
}

/// Enforce that a `{org_id}` path parameter matches the caller's tenant.
///
/// Platform principals (which legitimately operate cross-tenant) are
/// allowed through. For everyone else, a mismatch is a 404 — same shape
/// as a not-found rule, so a caller cannot probe org existence by
/// comparing 404 vs 403 vs 400.
fn enforce_org_match(principal: &RequestPrincipal, path_org_id: Uuid) -> ApiResult<()> {
    if principal.is_platform() {
        return Ok(());
    }
    let caller_org = require_tenant_id(principal)?;
    if caller_org != path_org_id {
        return Err(not_found("Organization"));
    }
    Ok(())
}

/// Require a manager-tier role in `org_id` for rule mutations.
///
/// `RequestPrincipal` proves membership only, so the role is read from the
/// caller's `organization_members` row (never the JWT). Platform principals
/// pass. Returns 403 for non-managers.
async fn require_manager(
    state: &AppState,
    principal: &RequestPrincipal,
    org_id: Uuid,
) -> ApiResult<()> {
    if principal.is_platform() {
        return Ok(());
    }
    let role_type = state
        .org_member_repo
        .get_user_role_type(org_id, principal.user_id)
        .await
        .map_err(db_error("Failed to resolve role"))?;
    let is_manager = role_type
        .as_deref()
        .and_then(common::tenant::TenantRole::from_role_type)
        .is_some_and(|role| role.is_manager());
    if is_manager {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role required to manage automation rules",
            )),
        ))
    }
}

fn not_found(resource: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorResponse::new(
            "NOT_FOUND",
            format!("{} not found", resource),
        )),
    )
}

fn db_error(label: &'static str) -> impl Fn(sqlx::Error) -> (StatusCode, Json<ErrorResponse>) {
    move |e| {
        tracing::error!(error = %e, "{}", label);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DATABASE_ERROR", label)),
        )
    }
}

/// Create automation router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Rules (Story 38.1-38.3)
        .route("/organizations/{org_id}/rules", get(list_rules))
        .route("/organizations/{org_id}/rules", post(create_rule))
        .route("/rules/{id}", get(get_rule))
        .route("/rules/{id}", put(update_rule))
        .route("/rules/{id}", delete(delete_rule))
        .route("/rules/{id}/toggle", post(toggle_rule))
        .route("/rules/{id}/logs", get(get_rule_logs))
        // Gap audit 3.1: run a rule now
        .route("/rules/{id}/run", post(run_rule))
        // Org-wide execution monitoring
        .route("/organizations/{org_id}/executions", get(list_executions))
        .route(
            "/organizations/{org_id}/executions/stats",
            get(execution_stats),
        )
        // Templates
        .route("/templates", get(list_templates))
        .route("/templates/{id}", get(get_template))
        .route(
            "/organizations/{org_id}/rules/from-template",
            post(create_from_template),
        )
}

// ==================== Types ====================

/// Organization ID path parameter.
#[derive(Debug, Deserialize, IntoParams)]
pub struct OrgIdPath {
    pub org_id: Uuid,
}

/// Rule ID path parameter.
#[derive(Debug, Deserialize, IntoParams)]
pub struct RuleIdPath {
    pub id: Uuid,
}

/// Template ID path parameter.
#[derive(Debug, Deserialize, IntoParams)]
pub struct TemplateIdPath {
    pub id: Uuid,
}

/// Rule logs query.
#[derive(Debug, Deserialize, IntoParams, ToSchema)]
pub struct RuleLogsQuery {
    #[serde(default = "default_limit")]
    pub limit: i32,
}

fn default_limit() -> i32 {
    50
}

/// Org-wide execution list query.
#[derive(Debug, Deserialize, IntoParams, ToSchema)]
pub struct ExecutionsQuery {
    /// Only executions started at or after this instant (RFC 3339).
    pub since: Option<chrono::DateTime<chrono::Utc>>,
    /// Exact log status (`pending`, `running`, `success`, `partial_failure`, `failed`).
    pub status: Option<String>,
    pub rule_id: Option<Uuid>,
    #[serde(default = "default_limit")]
    pub limit: i32,
    #[serde(default)]
    pub offset: i32,
}

/// Org-wide execution stats query.
#[derive(Debug, Deserialize, IntoParams, ToSchema)]
pub struct ExecutionStatsQuery {
    pub since: Option<chrono::DateTime<chrono::Utc>>,
    pub rule_id: Option<Uuid>,
}

/// Toggle rule request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ToggleRuleRequest {
    pub is_active: bool,
}

// ==================== Rules (Story 38.1-38.3) ====================

/// List automation rules for an organization.
#[utoipa::path(
    get,
    path = "/api/v1/automation/organizations/{org_id}/rules",
    params(OrgIdPath),
    responses(
        (status = 200, description = "Rules retrieved", body = Vec<WorkflowAutomationRule>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Organization not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn list_rules(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<OrgIdPath>,
) -> ApiResult<Json<Vec<WorkflowAutomationRule>>> {
    enforce_org_match(&principal, path.org_id)?;
    // Rule definitions carry webhook URLs + headers (often credentials) and
    // recipient lists, so reads are manager-only like the mutations and the
    // execution views. Bare org membership (a resident) is not enough.
    require_manager(&state, &principal, path.org_id).await?;

    let rules = state
        .automation_repo
        .list_rules(path.org_id)
        .await
        .map_err(db_error("Failed to list rules"))?;

    Ok(Json(rules))
}

/// Create an automation rule.
#[utoipa::path(
    post,
    path = "/api/v1/automation/organizations/{org_id}/rules",
    params(OrgIdPath),
    request_body = CreateAutomationRule,
    responses(
        (status = 201, description = "Rule created", body = WorkflowAutomationRule),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Organization not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn create_rule(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<OrgIdPath>,
    Json(data): Json<CreateAutomationRule>,
) -> ApiResult<(StatusCode, Json<WorkflowAutomationRule>)> {
    enforce_org_match(&principal, path.org_id)?;
    require_manager(&state, &principal, path.org_id).await?;
    validate_rule(&data.trigger_type, &data.trigger_config, &data.actions).map_err(invalid_rule)?;

    let rule = state
        .automation_repo
        .create_rule(path.org_id, principal.user_id, data)
        .await
        .map_err(db_error("Failed to create rule"))?;
    let rule = rescheduled(&state, rule).await;

    Ok((StatusCode::CREATED, Json(rule)))
}

/// Get an automation rule by ID.
#[utoipa::path(
    get,
    path = "/api/v1/automation/rules/{id}",
    params(RuleIdPath),
    responses(
        (status = 200, description = "Rule retrieved", body = WorkflowAutomationRule),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Rule not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn get_rule(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<RuleIdPath>,
) -> ApiResult<Json<WorkflowAutomationRule>> {
    let org_id = require_tenant_id(&principal)?;
    require_manager(&state, &principal, org_id).await?;

    let rule = state
        .automation_repo
        .find_rule_for_org(path.id, org_id)
        .await
        .map_err(db_error("Failed to get rule"))?;

    match rule {
        Some(r) => Ok(Json(r)),
        // 404 — not 403 — on cross-tenant access so a caller cannot
        // enumerate rule IDs by comparing not-found vs forbidden.
        None => Err(not_found("Rule")),
    }
}

/// Update an automation rule.
#[utoipa::path(
    put,
    path = "/api/v1/automation/rules/{id}",
    params(RuleIdPath),
    request_body = UpdateAutomationRule,
    responses(
        (status = 200, description = "Rule updated", body = WorkflowAutomationRule),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Rule not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn update_rule(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<RuleIdPath>,
    Json(data): Json<UpdateAutomationRule>,
) -> ApiResult<Json<WorkflowAutomationRule>> {
    let org_id = require_tenant_id(&principal)?;
    require_manager(&state, &principal, org_id).await?;

    // Validate the rule as it will look after the update.
    if data.trigger_type.is_some() || data.trigger_config.is_some() || data.actions.is_some() {
        let current = state
            .automation_repo
            .find_rule_for_org(path.id, org_id)
            .await
            .map_err(db_error("Failed to get rule"))?
            .ok_or_else(|| not_found("Rule"))?;
        validate_rule(
            data.trigger_type
                .as_deref()
                .unwrap_or(&current.trigger_type),
            data.trigger_config
                .as_ref()
                .unwrap_or(&current.trigger_config),
            data.actions.as_ref().unwrap_or(&current.actions),
        )
        .map_err(invalid_rule)?;
    }

    let rule = state
        .automation_repo
        .update_rule(path.id, org_id, data)
        .await
        .map_err(db_error("Failed to update rule"))?;

    match rule {
        Some(r) => Ok(Json(rescheduled(&state, r).await)),
        None => Err(not_found("Rule")),
    }
}

/// Delete an automation rule.
#[utoipa::path(
    delete,
    path = "/api/v1/automation/rules/{id}",
    params(RuleIdPath),
    responses(
        (status = 204, description = "Rule deleted"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Rule not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn delete_rule(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<RuleIdPath>,
) -> ApiResult<StatusCode> {
    let org_id = require_tenant_id(&principal)?;
    require_manager(&state, &principal, org_id).await?;

    let deleted = state
        .automation_repo
        .delete_rule(path.id, org_id)
        .await
        .map_err(db_error("Failed to delete rule"))?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found("Rule"))
    }
}

/// Toggle rule active status.
#[utoipa::path(
    post,
    path = "/api/v1/automation/rules/{id}/toggle",
    params(RuleIdPath),
    request_body = ToggleRuleRequest,
    responses(
        (status = 200, description = "Rule toggled"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Rule not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn toggle_rule(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<RuleIdPath>,
    Json(data): Json<ToggleRuleRequest>,
) -> ApiResult<StatusCode> {
    let org_id = require_tenant_id(&principal)?;
    require_manager(&state, &principal, org_id).await?;

    let toggled = state
        .automation_repo
        .toggle_rule(path.id, org_id, data.is_active)
        .await
        .map_err(db_error("Failed to toggle rule"))?;

    if !toggled {
        return Err(not_found("Rule"));
    }

    // Recompute `next_run_at` for the new state. Without this a schedule rule
    // re-enabled after a pause kept its stale (past) `next_run_at` and fired
    // off-schedule on the very next worker poll; pausing now clears it.
    let engine = AutomationEngine::from_state(&state);
    match engine.find_rule(path.id, org_id).await {
        Ok(Some(rule)) => {
            if let Err(e) = engine.reschedule(&rule).await {
                tracing::warn!(rule_id = %rule.id, error = %e, "Failed to reschedule toggled automation rule");
            }
        }
        Ok(None) => {}
        Err(e) => {
            tracing::warn!(rule_id = %path.id, error = %e, "Failed to reload toggled automation rule");
        }
    }

    Ok(StatusCode::OK)
}

/// Get execution logs for a rule.
#[utoipa::path(
    get,
    path = "/api/v1/automation/rules/{id}/logs",
    params(RuleIdPath, RuleLogsQuery),
    responses(
        (status = 200, description = "Logs retrieved", body = Vec<WorkflowAutomationLog>),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Rule not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn get_rule_logs(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<RuleIdPath>,
    Query(query): Query<RuleLogsQuery>,
) -> ApiResult<Json<Vec<WorkflowAutomationLog>>> {
    let org_id = require_tenant_id(&principal)?;
    require_manager(&state, &principal, org_id).await?;

    // Clamp at the handler boundary: an unbounded `?limit` is a
    // full-table-scan DoS and a negative one is a 500 from Postgres.
    let limit = clamp_limit(Some(i64::from(query.limit)), 50) as i32;
    let logs = state
        .automation_repo
        .get_rule_logs_for_org(path.id, org_id, limit)
        .await
        .map_err(db_error("Failed to get rule logs"))?;

    match logs {
        Some(l) => Ok(Json(l)),
        None => Err(not_found("Rule")),
    }
}

// ==================== Executions ====================

/// List automation executions across all rules of an organization.
#[utoipa::path(
    get,
    path = "/api/v1/automation/organizations/{org_id}/executions",
    params(OrgIdPath, ExecutionsQuery),
    responses(
        (status = 200, description = "Executions retrieved", body = AutomationExecutionList),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Manager role required"),
        (status = 404, description = "Organization not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn list_executions(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<OrgIdPath>,
    Query(query): Query<ExecutionsQuery>,
) -> ApiResult<Json<AutomationExecutionList>> {
    enforce_org_match(&principal, path.org_id)?;
    require_manager(&state, &principal, path.org_id).await?;

    let filter = AutomationExecutionFilter {
        since: query.since,
        status: query.status.filter(|s| !s.is_empty()),
        rule_id: query.rule_id,
    };
    let limit = i64::from(query.limit.clamp(1, 200));
    let offset = i64::from(query.offset.max(0));

    let list = state
        .automation_repo
        .list_executions_for_org(path.org_id, &filter, limit, offset)
        .await
        .map_err(db_error("Failed to list executions"))?;

    Ok(Json(list))
}

/// Aggregate automation execution statistics for an organization.
#[utoipa::path(
    get,
    path = "/api/v1/automation/organizations/{org_id}/executions/stats",
    params(OrgIdPath, ExecutionStatsQuery),
    responses(
        (status = 200, description = "Stats retrieved", body = AutomationExecutionStats),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Manager role required"),
        (status = 404, description = "Organization not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn execution_stats(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<OrgIdPath>,
    Query(query): Query<ExecutionStatsQuery>,
) -> ApiResult<Json<AutomationExecutionStats>> {
    enforce_org_match(&principal, path.org_id)?;
    require_manager(&state, &principal, path.org_id).await?;

    let filter = AutomationExecutionFilter {
        since: query.since,
        status: None,
        rule_id: query.rule_id,
    };

    let stats = state
        .automation_repo
        .execution_stats_for_org(path.org_id, &filter)
        .await
        .map_err(db_error("Failed to get execution stats"))?;

    Ok(Json(stats))
}

// ==================== Templates ====================

/// List all automation templates.
///
/// Templates are global (system-supplied or shared across tenants) but the
/// endpoint still requires authentication so anonymous callers cannot
/// enumerate the available trigger surface of the platform.
#[utoipa::path(
    get,
    path = "/api/v1/automation/templates",
    responses(
        (status = 200, description = "Templates retrieved", body = Vec<WorkflowAutomationTemplate>),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn list_templates(
    State(state): State<AppState>,
    _principal: RequestPrincipal,
) -> ApiResult<Json<Vec<WorkflowAutomationTemplate>>> {
    let templates = state
        .automation_repo
        .list_templates()
        .await
        .map_err(db_error("Failed to list templates"))?;

    Ok(Json(templates))
}

/// Get an automation template by ID.
///
/// Templates are global — auth-gated but not tenant-scoped (see
/// `list_templates`).
#[utoipa::path(
    get,
    path = "/api/v1/automation/templates/{id}",
    params(TemplateIdPath),
    responses(
        (status = 200, description = "Template retrieved", body = WorkflowAutomationTemplate),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Template not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn get_template(
    State(state): State<AppState>,
    _principal: RequestPrincipal,
    Path(path): Path<TemplateIdPath>,
) -> ApiResult<Json<WorkflowAutomationTemplate>> {
    let template = state
        .automation_repo
        .get_template(path.id)
        .await
        .map_err(db_error("Failed to get template"))?;

    match template {
        Some(t) => Ok(Json(t)),
        None => Err(not_found("Template")),
    }
}

/// Create a rule from a template.
#[utoipa::path(
    post,
    path = "/api/v1/automation/organizations/{org_id}/rules/from-template",
    params(OrgIdPath),
    request_body = CreateRuleFromTemplate,
    responses(
        (status = 201, description = "Rule created from template", body = WorkflowAutomationRule),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Template not found or organization not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn create_from_template(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<OrgIdPath>,
    Json(data): Json<CreateRuleFromTemplate>,
) -> ApiResult<(StatusCode, Json<WorkflowAutomationRule>)> {
    enforce_org_match(&principal, path.org_id)?;
    require_manager(&state, &principal, path.org_id).await?;

    let rule = state
        .automation_repo
        .create_from_template(path.org_id, principal.user_id, data)
        .await
        .map_err(db_error("Failed to create rule from template"))?;

    Ok((StatusCode::CREATED, Json(rule)))
}

/// Optional event data for a manual run.
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct RunRuleRequest {
    /// Data exposed to conditions and `{{placeholders}}` (e.g. `{"fault": {...}}`).
    #[serde(default)]
    pub data: Option<serde_json::Value>,
}

/// Run a rule's actions now (manual trigger, or a test run of any rule).
#[utoipa::path(
    post,
    path = "/api/v1/automation/rules/{id}/run",
    params(RuleIdPath),
    request_body = RunRuleRequest,
    responses(
        (status = 200, description = "Rule ran; per-action results"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Manager role required"),
        (status = 404, description = "Rule not found"),
        (status = 500, description = "Internal server error")
    ),
    security(("bearer_auth" = [])),
    tag = "Automation"
)]
pub async fn run_rule(
    State(state): State<AppState>,
    principal: RequestPrincipal,
    Path(path): Path<RuleIdPath>,
    body: Option<Json<RunRuleRequest>>,
) -> ApiResult<Json<RunSummary>> {
    let org_id = require_tenant_id(&principal)?;
    require_manager(&state, &principal, org_id).await?;

    let engine = AutomationEngine::from_state(&state);
    let rule = engine
        .find_rule(path.id, org_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to load rule for run");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DATABASE_ERROR", "Failed to load rule")),
            )
        })?
        .ok_or_else(|| not_found("Rule"))?;

    let mut data = body
        .and_then(|Json(b)| b.data)
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    data["event"] = serde_json::json!("manual");
    data["triggeredBy"] = serde_json::json!(principal.user_id);

    let summary = engine.run_rule(&rule, data, 0).await.map_err(|e| {
        tracing::error!(rule_id = %rule.id, error = %e, "Manual automation run failed");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("RUN_FAILED", "Failed to run rule")),
        )
    })?;
    Ok(Json(summary))
}

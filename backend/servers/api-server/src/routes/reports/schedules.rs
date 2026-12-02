//! Report schedule management & execution history (Epic 81).
//!
//! Split out of `reports/mod.rs` (watch-module decomposition, 2026-11-29) along
//! the generation-vs-scheduling domain seam. This submodule owns the
//! schedule-lifecycle (pause/resume), execution-history, and schedule-CRUD
//! handlers; the on-demand report *generation* handlers remain in `mod.rs`.
//!
//! Behavior-preserving move: the public handler/type names are re-exported from
//! `reports` (see `pub use schedules::*` in `mod.rs`) so `router()`, the OpenAPI
//! path registration, and every caller resolve exactly as before.
//!
//! Every handler runs its queries on the tenant-scoped `RlsConnection` and
//! releases it on all paths: the tables have FORCE RLS, so the bare pool (no
//! org GUC) would see no rows.

use api_core::extractors::RlsConnection;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use chrono_tz::Tz;
use common::errors::ErrorResponse;
use db::models::{
    report_schedule::ExecutionHistoryQuery, ExecutionDownloadUrl, ExecutionHistoryResponse,
    ReportExecution, ReportSchedule,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::schedule_cadence::{
    compute_first_next_run, compute_next_run_from_cron, parse_time_hhmm, validate_cron_expression,
    DEFAULT_SCHEDULE_TIME, VALID_SCHEDULE_FORMATS, VALID_SCHEDULE_FREQUENCIES,
};
use crate::state::AppState;

/// Pause a report schedule (Story 81.1).
///
/// # Security (closes #646)
///
/// Uses `RlsConnection` so the caller's org membership is re-verified against
/// the database on every request (not JWT claims). The `caller_org_id` is
/// threaded into the repository UPDATE WHERE clause, preventing cross-tenant
/// IDOR: a principal in org B cannot pause a schedule belonging to org A.
/// Manager role or above is required to mutate schedules.
#[utoipa::path(
    put,
    path = "/api/v1/reports/schedules/{id}/pause",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Schedule ID")),
    responses(
        (status = 200, description = "Schedule paused", body = ReportSchedule),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
        (status = 404, description = "Schedule not found", body = ErrorResponse),
    )
)]
pub async fn pause_schedule(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<ReportSchedule>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: only manager-tier roles may mutate report schedules.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to modify report schedules",
            )),
        ));
    }
    let caller_org_id = rls.tenant_id();

    let result = state
        .report_schedule_repo
        .pause(rls.conn(), id, caller_org_id)
        .await;
    rls.release().await;

    result.map(Json).map_err(|e| match e {
        common::errors::AppError::NotFound(_) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new(
                "SCHEDULE_NOT_FOUND",
                "Report schedule not found",
            )),
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DB_ERROR", "Failed to pause schedule")),
        ),
    })
}

/// Resume a paused report schedule (Story 81.1).
///
/// # Security (closes #646)
///
/// Uses `RlsConnection` so the caller's org membership is re-verified against
/// the database on every request (not JWT claims). The `caller_org_id` is
/// threaded into the repository UPDATE WHERE clause, preventing cross-tenant
/// IDOR: a principal in org B cannot resume a schedule belonging to org A.
/// Manager role or above is required to mutate schedules.
#[utoipa::path(
    put,
    path = "/api/v1/reports/schedules/{id}/resume",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Schedule ID")),
    responses(
        (status = 200, description = "Schedule resumed", body = ReportSchedule),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
        (status = 404, description = "Schedule not found", body = ErrorResponse),
    )
)]
pub async fn resume_schedule(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<ReportSchedule>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: only manager-tier roles may mutate report schedules.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to modify report schedules",
            )),
        ));
    }
    let caller_org_id = rls.tenant_id();

    let result = state
        .report_schedule_repo
        .resume(rls.conn(), id, caller_org_id)
        .await;
    rls.release().await;

    result.map(Json).map_err(|e| match e {
        common::errors::AppError::NotFound(_) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new(
                "SCHEDULE_NOT_FOUND",
                "Report schedule not found",
            )),
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DB_ERROR", "Failed to resume schedule")),
        ),
    })
}

/// Query parameters for listing execution history (Story 81.2).
#[derive(Debug, Deserialize, IntoParams)]
pub struct ListExecutionsParams {
    /// Filter by execution status (pending, running, completed, failed, cancelled, skipped).
    pub status: Option<String>,
    /// Filter executions started on or after this timestamp (RFC 3339).
    pub date_from: Option<chrono::DateTime<chrono::Utc>>,
    /// Filter executions started on or before this timestamp (RFC 3339).
    pub date_to: Option<chrono::DateTime<chrono::Utc>>,
    /// Maximum number of executions to return (1–100, default 20).
    #[serde(default = "default_execution_limit")]
    pub limit: i64,
    /// Zero-based offset for pagination.
    #[serde(default)]
    pub offset: i64,
}

fn default_execution_limit() -> i64 {
    20
}

/// Valid execution status values for query filtering.
const VALID_EXECUTION_STATUSES: &[&str] = &[
    "pending",
    "running",
    "completed",
    "failed",
    "cancelled",
    "skipped",
];

/// Build a per-execution download URL when the execution has a file ready.
///
/// The URL points to `GET /api/v1/reports/executions/{id}/download` which
/// generates a presigned S3 URL. We only populate the field when `file_key`
/// is set (i.e. the execution actually produced a file).
fn execution_download_url(exec: &db::models::report_schedule::ReportExecution) -> Option<String> {
    if exec.file_key.is_some() {
        Some(format!("/api/v1/reports/executions/{}/download", exec.id))
    } else {
        None
    }
}

/// List execution history for a report schedule (Story 81.2).
///
/// Returns a paginated log of all past and current executions for the given
/// schedule, ordered by `started_at` descending (most recent first). Each
/// completed execution that produced a file includes a `download_url` pointing
/// to the presigned file-download endpoint.
///
/// # Security (closes #647)
///
/// Uses `RlsConnection` so the caller's org membership is re-verified against
/// the database. The schedule existence check uses the org-scoped
/// `get_by_id_scoped` query, preventing a principal in org B from listing
/// executions belonging to org A's schedule.
#[utoipa::path(
    get,
    path = "/api/v1/reports/schedules/{id}/executions",
    tag = "reports",
    params(
        ("id" = Uuid, Path, description = "Schedule ID"),
        ListExecutionsParams,
    ),
    responses(
        (status = 200, description = "Paginated execution history", body = ExecutionHistoryResponse),
        (status = 400, description = "Invalid query parameters", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Schedule not found", body = ErrorResponse),
    )
)]
pub async fn list_schedule_executions(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
    Query(params): Query<ListExecutionsParams>,
) -> Result<Json<ExecutionHistoryResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Validate status filter
    if let Some(ref s) = params.status {
        if !VALID_EXECUTION_STATUSES.contains(&s.to_lowercase().as_str()) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "INVALID_STATUS",
                    "status must be one of: pending, running, completed, failed, cancelled, skipped",
                )),
            ));
        }
    }

    // Validate limit bounds
    if !(1_i64..=100).contains(&params.limit) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_LIMIT",
                "limit must be between 1 and 100",
            )),
        ));
    }

    // Validate offset
    if params.offset < 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_OFFSET",
                "offset must be non-negative",
            )),
        ));
    }

    // Validate date range when both are provided
    if let (Some(from), Some(to)) = (params.date_from, params.date_to) {
        if from > to {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "INVALID_DATE_RANGE",
                    "date_from must be before or equal to date_to",
                )),
            ));
        }
    }

    let caller_org_id = rls.tenant_id();

    // Both lookups run on the tenant-scoped RLS connection (the tables have
    // FORCE RLS, so the bare pool would see no rows); the connection is
    // released on every path once the block completes.
    let result: Result<ExecutionHistoryResponse, (StatusCode, Json<ErrorResponse>)> = async {
        // Verify the schedule exists AND belongs to the caller's org before
        // querying executions.  This prevents cross-tenant IDOR (#647): a principal
        // in org B cannot enumerate executions for org A's schedule even if they
        // know the UUID.  Returns the same 404 for "not found" and "wrong org".
        let schedule = state
            .report_schedule_repo
            .get_by_id_scoped(rls.conn(), id, caller_org_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, schedule_id = %id, "Failed to look up report schedule");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DB_ERROR", "Failed to look up schedule")),
                )
            })?;

        if schedule.is_none() {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "SCHEDULE_NOT_FOUND",
                    "Report schedule not found",
                )),
            ));
        }

        let query = ExecutionHistoryQuery {
            schedule_id: id,
            status: params.status.map(|s| s.to_lowercase()),
            date_from: params.date_from,
            date_to: params.date_to,
            limit: params.limit,
            offset: params.offset,
        };

        state
            .report_schedule_repo
            .list_executions(rls.conn(), query)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, schedule_id = %id, "Failed to list execution history");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DB_ERROR", "Failed to list executions")),
                )
            })
    }
    .await;
    rls.release().await;
    let mut response = result?;

    // Populate download_url for each execution that produced a file.
    for exec in &mut response.executions {
        let url = execution_download_url(exec);
        exec.download_url = url;
    }

    Ok(Json(response))
}

/// Get a single report execution by ID (Story 81.2).
///
/// # Security (closes #647)
///
/// Uses `RlsConnection` and `get_execution_scoped` which joins through
/// `report_schedules.organization_id` — a principal in org B cannot read
/// executions belonging to org A's schedules.
#[utoipa::path(
    get,
    path = "/api/v1/reports/executions/{id}",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Execution ID")),
    responses(
        (status = 200, description = "Report execution", body = ReportExecution),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Execution not found", body = ErrorResponse),
    )
)]
pub async fn get_execution(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<ReportExecution>, (StatusCode, Json<ErrorResponse>)> {
    let caller_org_id = rls.tenant_id();

    let result = state
        .report_schedule_repo
        .get_execution_scoped(rls.conn(), id, caller_org_id)
        .await;
    rls.release().await;

    result
        .map_err(|e| {
            tracing::error!(error = %e, execution_id = %id, "Failed to get execution");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get execution")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "EXECUTION_NOT_FOUND",
                    "Report execution not found",
                )),
            )
        })
        .map(Json)
}

/// Get presigned download URL for a completed report execution (Story 81.2).
///
/// # Security (closes #647)
///
/// Uses `RlsConnection` and validates the execution belongs to the caller's org
/// (via `get_execution_scoped`) before generating a download URL.  This prevents
/// cross-tenant IDOR where a principal in org B could obtain a file URL for
/// org A's execution by supplying a known execution UUID.
#[utoipa::path(
    get,
    path = "/api/v1/reports/executions/{id}/download",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Execution ID")),
    responses(
        (status = 200, description = "Download URL", body = ExecutionDownloadUrl),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Execution not found", body = ErrorResponse),
    )
)]
pub async fn get_execution_download_url(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<ExecutionDownloadUrl>, (StatusCode, Json<ErrorResponse>)> {
    let caller_org_id = rls.tenant_id();

    // Verify the execution belongs to the caller's org before generating a URL.
    let result = state
        .report_schedule_repo
        .get_execution_scoped(rls.conn(), id, caller_org_id)
        .await;
    rls.release().await;

    let execution = result
        .map_err(|e| {
            tracing::error!(
                error = %e,
                execution_id = %id,
                org_id = %caller_org_id,
                "Failed to look up execution for download URL"
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get execution")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "EXECUTION_NOT_FOUND",
                    "Report execution not found",
                )),
            )
        })?;

    // Derive MIME type from file extension.
    let file_name = execution
        .file_name
        .as_deref()
        .unwrap_or("report.pdf")
        .to_string();
    let content_type = if file_name.ends_with(".pdf") {
        "application/pdf"
    } else if file_name.ends_with(".xlsx") {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    } else {
        "text/csv"
    };

    let file_key = execution.file_key.ok_or_else(|| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ErrorResponse::new(
                "NO_FILE_YET",
                "Execution does not have a completed file yet",
            )),
        )
    })?;

    // Mint a short-lived presigned S3 URL for the stored report file.
    let storage = state.storage_service.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse::new(
                "STORAGE_NOT_CONFIGURED",
                "File storage is not configured",
            )),
        )
    })?;
    let presigned = storage
        .generate_presigned_download_url(&file_key, None)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, execution_id = %id, "Failed to presign report download");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "STORAGE_ERROR",
                    "Failed to create download link",
                )),
            )
        })?;
    let url = presigned.url;
    let expires_at = presigned.expires_at;

    Ok(Json(ExecutionDownloadUrl {
        url,
        expires_at,
        file_name,
        content_type: content_type.to_string(),
    }))
}

/// Retry a failed report execution (Story 81.2).
///
/// # Security (closes #647)
///
/// Uses `RlsConnection` and `retry_execution_scoped` which verifies the
/// execution's parent schedule belongs to the caller's org before performing
/// the status reset.  Manager role or above is required — retrying an execution
/// is a mutating action equivalent to resuming a schedule.
#[utoipa::path(
    post,
    path = "/api/v1/reports/executions/{id}/retry",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Execution ID")),
    responses(
        (status = 200, description = "Execution queued for retry", body = ReportExecution),
        (status = 400, description = "Execution is not in failed state", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
        (status = 404, description = "Execution not found", body = ErrorResponse),
    )
)]
pub async fn retry_execution(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<ReportExecution>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: only manager-tier roles may trigger re-execution.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to retry report executions",
            )),
        ));
    }
    let caller_org_id = rls.tenant_id();

    let result = state
        .report_schedule_repo
        .retry_execution_scoped(rls.conn(), id, caller_org_id)
        .await;
    rls.release().await;

    result.map(Json).map_err(|e| match e {
        common::errors::AppError::NotFound(_) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new(
                "EXECUTION_NOT_FOUND",
                "Report execution not found",
            )),
        ),
        common::errors::AppError::BadRequest(msg) => (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_STATE", msg.as_str())),
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DB_ERROR", "Failed to retry execution")),
        ),
    })
}

// ============================================================================
// gap-81-1: Create report schedule
// ============================================================================

/// Query parameters for `GET /api/v1/reports/schedules` (issue #2324).
#[derive(Debug, Deserialize, IntoParams)]
pub struct ListSchedulesQuery {
    /// Accepted for client compatibility but **ignored for scoping** — the
    /// organisation is always taken from the authenticated `RlsConnection`
    /// tenant, never a client-supplied value, so a caller cannot list another
    /// org's schedules.
    #[serde(default)]
    #[allow(dead_code)]
    pub organization_id: Option<Uuid>,
    /// Optional filter: only schedules for this (opaque) `report_id`.
    pub report_id: Option<Uuid>,
    /// Optional filter: `true` = active only, `false` = paused/inactive only.
    pub is_active: Option<bool>,
}

/// Response for `GET /api/v1/reports/schedules` (issue #2324).
#[derive(Debug, Serialize, ToSchema)]
pub struct ListSchedulesResponse {
    /// Schedules belonging to the caller's organisation, newest first.
    pub schedules: Vec<ReportSchedule>,
    /// Number of schedules returned.
    pub total: usize,
}

/// List report schedules for the authenticated tenant (issue #2324).
///
/// Backs the ppt-web Schedules tab (`useReportSchedules` → `listSchedules()`),
/// which before this endpoint existed called a route the router only registered
/// as POST — so the list never loaded (405) and a freshly created schedule was
/// invisible. Any authenticated org member may read their org's schedules.
///
/// # Security
///
/// Uses `RlsConnection` so the tenant is re-derived from the database session,
/// and the repository query filters on `organization_id = rls.tenant_id()` —
/// a principal can never see another org's schedules even by guessing IDs.
#[utoipa::path(
    get,
    path = "/api/v1/reports/schedules",
    tag = "reports",
    params(ListSchedulesQuery),
    responses(
        (status = 200, description = "Schedules for the caller's organisation", body = ListSchedulesResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    )
)]
pub async fn list_schedules(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Query(query): Query<ListSchedulesQuery>,
) -> Result<Json<ListSchedulesResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Tenant scoping comes from the authenticated context, not the query string.
    let caller_org_id = rls.tenant_id();

    let result = state
        .report_schedule_repo
        .list_by_org(rls.conn(), caller_org_id, query.report_id, query.is_active)
        .await;
    rls.release().await;

    let schedules = result.map_err(|e| {
        tracing::error!(
            error = %e,
            org_id = %caller_org_id,
            "Failed to list report schedules"
        );
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "DB_ERROR",
                "Failed to list report schedules",
            )),
        )
    })?;

    let total = schedules.len();
    Ok(Json(ListSchedulesResponse { schedules, total }))
}

/// Request body for `POST /api/v1/reports/schedules`.
///
/// `organization_id` is intentionally absent — it is derived from the
/// authenticated tenant so a caller cannot create a schedule in another org.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateScheduleRequest {
    /// Report definition this schedule generates.
    ///
    /// `report_id` is intentionally **opaque** (issue #2198): the reports this
    /// system generates (fault statistics, occupancy, consumption, …) are
    /// computed on demand from live data and are *not* rows in a
    /// report-definitions table, so there is nothing to validate `report_id`
    /// against for existence or ownership — and `report_schedules.report_id`
    /// carries no foreign key by design. The handler rejects only the nil UUID
    /// as an obvious client bug; any other value is stored verbatim and the
    /// report-type it names is resolved by the scheduler at fire time.
    pub report_id: Uuid,
    /// Human-readable schedule name.
    pub name: String,
    /// Delivery cadence: `daily`, `weekly`, or `monthly`.
    pub frequency: String,
    /// Day of week (0=Sunday … 6=Saturday). Required when `frequency = weekly`.
    pub day_of_week: Option<i32>,
    /// Day of month (1–31). Required when `frequency = monthly`.
    pub day_of_month: Option<i32>,
    /// Delivery time of day in `HH:MM` (24h). Defaults to `08:00`.
    pub time: Option<String>,
    /// IANA timezone for the delivery time. Defaults to `UTC`.
    pub timezone: Option<String>,
    /// Export format: `pdf`, `excel`, or `csv`. Defaults to `pdf`.
    pub format: Option<String>,
    /// Recipient email addresses (max 50).
    #[serde(default)]
    pub recipients: Vec<String>,
    /// Optional 5-field UNIX cron expression (issue #2303, finding 2).
    ///
    /// When provided it is the schedule's cadence source of truth: `next_run_at`
    /// is computed from it via the same cron walker `update_schedule` uses (not
    /// from `frequency`/`time`), and it is persisted so a row is never created
    /// with a cron/legacy split-brain. Omit it to use the legacy
    /// `frequency`/`day_of_week`/`day_of_month`/`time` cadence.
    pub cron_expression: Option<String>,
}

/// Create a new report schedule (gap-81-1).
///
/// Persists a new `report_schedules` row for the authenticated tenant and
/// returns it with `201 Created`. Replaces the previous stub which never
/// persisted the schedule.
///
/// # Security
///
/// Uses `RlsConnection` so the caller's role and tenant are re-verified against
/// the database (not JWT claims). Manager role or above is required, and the
/// new schedule's `organization_id` is taken from `rls.tenant_id()` — never the
/// request body — preventing cross-tenant creation.
#[utoipa::path(
    post,
    path = "/api/v1/reports/schedules",
    tag = "reports",
    request_body = CreateScheduleRequest,
    responses(
        (status = 201, description = "Schedule created", body = ReportSchedule),
        (status = 400, description = "Validation error", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
    )
)]
pub async fn create_schedule(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(req): Json<CreateScheduleRequest>,
) -> Result<(StatusCode, Json<ReportSchedule>), (StatusCode, Json<ErrorResponse>)> {
    // RBAC: only manager-tier roles may create report schedules. Role is derived
    // from the DB-backed `RlsConnection`, NOT from JWT claims.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to create report schedules",
            )),
        ));
    }
    // Tenant for the new schedule comes from the authenticated context.
    let caller_org_id = rls.tenant_id();

    // Validation is CPU-only, so it runs before touching the connection.
    let validated = match validate_create_request(&req) {
        Ok(v) => v,
        Err(e) => {
            rls.release().await;
            return Err(e);
        }
    };

    let result = state
        .report_schedule_repo
        .create(
            rls.conn(),
            db::models::report_schedule::NewReportSchedule {
                organization_id: caller_org_id,
                report_id: req.report_id,
                name: validated.name,
                frequency: validated.frequency,
                day_of_week: req.day_of_week,
                day_of_month: req.day_of_month,
                time: validated.time,
                timezone: validated.timezone,
                format: validated.format,
                recipients: req.recipients,
                next_run_at: validated.next_run_at,
                cron_expression: validated.cron_expression,
            },
        )
        .await;
    rls.release().await;

    let schedule = result.map_err(|e| {
        tracing::error!(
            error = %e,
            org_id = %caller_org_id,
            report_id = %req.report_id,
            "Failed to create report schedule"
        );
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DB_ERROR", "Failed to create schedule")),
        )
    })?;

    Ok((StatusCode::CREATED, Json(schedule)))
}

/// Normalised, validated fields of a [`CreateScheduleRequest`].
struct ValidatedCreateSchedule {
    name: String,
    frequency: String,
    time: String,
    timezone: String,
    format: String,
    cron_expression: Option<String>,
    next_run_at: Option<chrono::DateTime<Utc>>,
}

/// Validate and normalise a create request (pure — no DB access).
fn validate_create_request(
    req: &CreateScheduleRequest,
) -> Result<ValidatedCreateSchedule, (StatusCode, Json<ErrorResponse>)> {
    // `report_id` is opaque (no report-definitions table / no FK — see the
    // CreateScheduleRequest doc, issue #2198). Reject only the obviously-bogus
    // nil UUID; any other value is persisted as-is.
    if req.report_id.is_nil() {
        return Err(bad_request(
            "INVALID_REPORT_ID",
            "report_id must not be the nil UUID",
        ));
    }

    let name = req.name.trim();
    if name.is_empty() {
        return Err(bad_request("EMPTY_NAME", "Schedule name must not be empty"));
    }

    let frequency = req.frequency.to_lowercase();
    if !VALID_SCHEDULE_FREQUENCIES.contains(&frequency.as_str()) {
        return Err(bad_request(
            "INVALID_FREQUENCY",
            "frequency must be one of: daily, weekly, monthly",
        ));
    }

    // Weekly schedules need a day-of-week; monthly schedules need a day-of-month.
    match frequency.as_str() {
        "weekly" => match req.day_of_week {
            Some(d) if (0..=6).contains(&d) => {}
            _ => {
                return Err(bad_request(
                    "INVALID_DAY_OF_WEEK",
                    "weekly schedules require day_of_week in 0..=6 (0=Sunday)",
                ))
            }
        },
        "monthly" => match req.day_of_month {
            Some(d) if (1..=31).contains(&d) => {}
            _ => {
                return Err(bad_request(
                    "INVALID_DAY_OF_MONTH",
                    "monthly schedules require day_of_month in 1..=31",
                ))
            }
        },
        _ => {}
    }
    // Range-check any provided day fields even when not required by frequency.
    if let Some(d) = req.day_of_week {
        if !(0..=6).contains(&d) {
            return Err(bad_request(
                "INVALID_DAY_OF_WEEK",
                "day_of_week must be in 0..=6 (0=Sunday)",
            ));
        }
    }
    if let Some(d) = req.day_of_month {
        if !(1..=31).contains(&d) {
            return Err(bad_request(
                "INVALID_DAY_OF_MONTH",
                "day_of_month must be in 1..=31",
            ));
        }
    }

    let time = req
        .time
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(DEFAULT_SCHEDULE_TIME)
        .to_string();
    let Some((time_hour, time_minute)) = parse_time_hhmm(&time) else {
        return Err(bad_request(
            "INVALID_TIME",
            "time must be a 24-hour HH:MM value (e.g. \"08:30\")",
        ));
    };

    let format = req
        .format
        .as_deref()
        .map(str::to_lowercase)
        .unwrap_or_else(|| "pdf".to_string());
    if !VALID_SCHEDULE_FORMATS.contains(&format.as_str()) {
        return Err(bad_request(
            "INVALID_FORMAT",
            "format must be one of: pdf, excel, csv",
        ));
    }

    if req.recipients.len() > 50 {
        return Err(bad_request(
            "TOO_MANY_RECIPIENTS",
            "A schedule may have at most 50 recipients",
        ));
    }
    for email in &req.recipients {
        if !crate::services::auth::AuthService::validate_email(email) {
            return Err(bad_request(
                "INVALID_RECIPIENT_EMAIL",
                format!("Invalid recipient email address: {email}"),
            ));
        }
    }

    let timezone = req
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or("UTC")
        .to_string();
    // The timezone is the basis for the scheduler's delivery-time math, so an
    // unrecognised value is a latent break — reject it at the edge (issue #2198)
    // instead of storing e.g. "Mars/Phobos".
    let Ok(tz) = timezone.parse::<Tz>() else {
        return Err(bad_request(
            "INVALID_TIMEZONE",
            "timezone must be a valid IANA timezone name (e.g. \"Europe/Bratislava\")",
        ));
    };

    // issue #2303 (finding 2): a caller may supply a `cron_expression` at create
    // time. When present it is the cadence source of truth — validate it and
    // compute the first fire from the cron walker (the SAME path edits use) so a
    // row is never created with a cron/legacy split-brain. The legacy
    // frequency/time columns are still stored (they are NOT NULL in the schema)
    // but `compute_next_run_for_schedule` treats cron_expression as authoritative
    // for all later scheduling math.
    let cron_expression = match req.cron_expression.as_deref().map(str::trim) {
        Some(cron) if !cron.is_empty() => {
            if !validate_cron_expression(cron) {
                return Err(bad_request(
                    "INVALID_CRON_EXPRESSION",
                    "cron_expression must be a valid 5-field UNIX cron expression \
             (e.g. \"0 8 * * 1\")",
                ));
            }
            Some(cron.to_string())
        }
        _ => None,
    };

    // Compute the first fire time now so the row is schedulable immediately;
    // otherwise a due-work query (`WHERE next_run_at <= NOW()`) would never
    // pick up a freshly created schedule (issue #2198). Route through the cron
    // walker when a cron_expression was supplied, else the legacy walker.
    let next_run_at = match cron_expression.as_deref() {
        Some(cron) => compute_next_run_from_cron(Utc::now().with_timezone(&tz), cron),
        None => compute_first_next_run(
            &frequency,
            req.day_of_week,
            req.day_of_month,
            time_hour,
            time_minute,
            tz,
        ),
    };

    Ok(ValidatedCreateSchedule {
        name: name.to_string(),
        frequency,
        time,
        timezone,
        format,
        cron_expression,
        next_run_at,
    })
}

/// Small helper to build a `400 Bad Request` error tuple.
fn bad_request(
    code: &'static str,
    message: impl Into<String>,
) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse::new(code, message.into())),
    )
}

// ============================================================================
// gap-81-1: Update report schedule (cron_expression, recipients, enabled)
// ============================================================================

/// Request body for `PUT /api/v1/reports/schedules/{id}`.
///
/// All fields are optional — omit a field to leave the current value unchanged.
#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateScheduleRequest {
    /// Cron expression (5-field UNIX syntax, e.g. `"0 8 * * 1"` = every Monday at 08:00).
    pub cron_expression: Option<String>,
    /// Recipient email addresses (max 50). Replaces the existing list.
    pub recipients: Option<Vec<String>>,
    /// `true` activates the schedule; `false` pauses it.
    pub enabled: Option<bool>,
}

/// Update a report schedule (gap-81-1).
///
/// Partial-update semantics: any field omitted from the request body is left unchanged.
///
/// # Security (closes #614, #624)
///
/// Uses `RlsConnection` (not the deprecated `AuthUser`) so that:
/// - The caller's tenant membership is **re-verified against the database** on
///   every request (defends against stale JWT role claims / leak #10).
/// - The RBAC check (`is_manager()`) is performed against the DB-derived role
///   stored in `RlsConnection`, not the JWT `role` claim.
/// - The caller's `tenant_id` is threaded into the repository UPDATE as
///   `organization_id`, preventing cross-tenant mutation (closes #624).
#[utoipa::path(
    put,
    path = "/api/v1/reports/schedules/{id}",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Schedule ID")),
    request_body = UpdateScheduleRequest,
    responses(
        (status = 200, description = "Updated schedule", body = ReportSchedule),
        (status = 400, description = "Validation error", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
        (status = 404, description = "Schedule not found", body = ErrorResponse),
    )
)]
pub async fn update_schedule(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateScheduleRequest>,
) -> Result<Json<ReportSchedule>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: only manager-tier roles may mutate report schedules.
    // Role is derived from the DB-backed `RlsConnection`, NOT from JWT claims.
    // This closes #614: a user with a stale JWT claiming a higher role cannot
    // bypass the check because `rls.role()` reflects current DB state.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to modify report schedules",
            )),
        ));
    }

    // Capture the caller's tenant_id for cross-tenant WHERE scoping (closes #624).
    let caller_org_id = rls.tenant_id();

    // Validation is CPU-only, so it runs before touching the connection.
    if let Err(e) = validate_update_request(&req) {
        rls.release().await;
        return Err(e);
    }

    // The connection is released on every path once the lookup + UPDATE block completes.
    let result: Result<Json<ReportSchedule>, (StatusCode, Json<ErrorResponse>)> = async {
        // When the cron expression changes, recompute the next fire time from the
        // NEW expression so the schedule fires at the edited cadence instead of the
        // stale time carried over from the previous expression (issue #2242). The
        // cron is evaluated in the schedule's stored timezone, so load the existing
        // row to read it; an unknown/missing row surfaces as the same 404 the
        // UPDATE would return.
        let next_run_at = if let Some(ref cron) = req.cron_expression {
            let existing = state
                .report_schedule_repo
                .get_by_id_scoped(rls.conn(), id, caller_org_id)
                .await
                .map_err(|e| {
                    tracing::error!(
                        error = %e,
                        schedule_id = %id,
                        org_id = %caller_org_id,
                        "Failed to load schedule for next_run_at recompute"
                    );
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse::new("DB_ERROR", "Failed to update schedule")),
                    )
                })?
                .ok_or_else(|| {
                    (
                        StatusCode::NOT_FOUND,
                        Json(ErrorResponse::new(
                            "SCHEDULE_NOT_FOUND",
                            "Report schedule not found",
                        )),
                    )
                })?;
            // A stored timezone always validates (create-time rejects bad ones),
            // but fall back to UTC rather than fail an edit if it somehow doesn't.
            let tz: Tz = existing.timezone.parse().unwrap_or(chrono_tz::UTC);
            compute_next_run_from_cron(Utc::now().with_timezone(&tz), cron)
        } else {
            None
        };

        // Apply updates and persist.
        // The repository enforces `AND organization_id = caller_org_id` in the
        // UPDATE WHERE clause so a cross-tenant attempt silently returns 404.
        let updated = state
            .report_schedule_repo
            .update_schedule(
                rls.conn(),
                id,
                caller_org_id,
                req.cron_expression,
                req.recipients,
                req.enabled,
                next_run_at,
            )
            .await
            .map_err(|e| {
                tracing::error!(
                    error = %e,
                    schedule_id = %id,
                    org_id = %caller_org_id,
                    "Failed to update schedule"
                );
                match e {
                    common::errors::AppError::NotFound(_) => (
                        StatusCode::NOT_FOUND,
                        Json(ErrorResponse::new(
                            "SCHEDULE_NOT_FOUND",
                            "Report schedule not found",
                        )),
                    ),
                    _ => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse::new("DB_ERROR", "Failed to update schedule")),
                    ),
                }
            })?;
        Ok(Json(updated))
    }
    .await;
    rls.release().await;
    result
}

/// Validate an update request (pure — no DB access).
fn validate_update_request(
    req: &UpdateScheduleRequest,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    // At least one field must be supplied.
    if req.cron_expression.is_none() && req.recipients.is_none() && req.enabled.is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "EMPTY_UPDATE",
                "At least one of cron_expression, recipients, or enabled must be provided",
            )),
        ));
    }
    // Validate cron expression when present.
    if let Some(ref cron) = req.cron_expression {
        if !validate_cron_expression(cron) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "INVALID_CRON_EXPRESSION",
                    "cron_expression must be a valid 5-field UNIX cron expression \
                 (e.g. \"0 8 * * 1\")",
                )),
            ));
        }
    }
    // Validate recipient email addresses when present.
    if let Some(ref recipients) = req.recipients {
        if recipients.len() > 50 {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "TOO_MANY_RECIPIENTS",
                    "A schedule may have at most 50 recipients",
                )),
            ));
        }
        for email in recipients {
            if !crate::services::auth::AuthService::validate_email(email) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse::new(
                        "INVALID_RECIPIENT_EMAIL",
                        format!("Invalid recipient email address: {email}"),
                    )),
                ));
            }
        }
    }
    Ok(())
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    /// Build a minimal `ReportExecution` for unit tests, varying only `file_key`.
    fn execution_with_file_key(file_key: Option<&str>) -> ReportExecution {
        let now = Utc::now();
        ReportExecution {
            id: Uuid::nil(),
            schedule_id: Uuid::nil(),
            status: "completed".to_string(),
            started_at: now,
            completed_at: Some(now),
            duration_ms: Some(10),
            file_key: file_key.map(str::to_string),
            file_name: Some("report.pdf".to_string()),
            file_size: Some(1024),
            error_code: None,
            error_message: None,
            error_details: None,
            created_at: now,
            download_url: None,
        }
    }

    /// Regression guard for the watch-module split (2026-11-29): the
    /// execution → download-URL mapping must stay behavior-preserving after the
    /// schedule handlers moved out of `reports/mod.rs`. A completed execution
    /// with a `file_key` gets a per-id download path; one without stays `None`.
    #[test]
    fn execution_download_url_is_populated_only_when_file_key_present() {
        let with_file = execution_with_file_key(Some("org/report.pdf"));
        let url = execution_download_url(&with_file);
        assert_eq!(
            url,
            Some(format!(
                "/api/v1/reports/executions/{}/download",
                with_file.id
            ))
        );

        let without_file = execution_with_file_key(None);
        assert_eq!(execution_download_url(&without_file), None);
    }

    /// The default execution-history page size and the accepted status filter
    /// set are validation inputs the list handler depends on — pin them so a
    /// later edit to the moved constants is caught.
    #[test]
    fn execution_list_defaults_and_status_filter_are_stable() {
        assert_eq!(default_execution_limit(), 20);
        for s in [
            "pending",
            "running",
            "completed",
            "failed",
            "cancelled",
            "skipped",
        ] {
            assert!(VALID_EXECUTION_STATUSES.contains(&s), "missing status: {s}");
        }
        assert!(!VALID_EXECUTION_STATUSES.contains(&"bogus"));
    }
}

// ============================================================================
// Gap audit 3.1: delete schedule / run now
// ============================================================================

fn require_manager_role(rls: &RlsConnection) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    if rls.role().is_manager() {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to manage report schedules",
            )),
        ))
    }
}

/// Delete a report schedule and its execution history.
#[utoipa::path(
    delete,
    path = "/api/v1/reports/schedules/{id}",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Schedule ID")),
    responses(
        (status = 204, description = "Schedule deleted"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
        (status = 404, description = "Schedule not found", body = ErrorResponse),
    )
)]
pub async fn delete_schedule(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, Json<ErrorResponse>)> {
    if let Err(e) = require_manager_role(&rls) {
        rls.release().await;
        return Err(e);
    }
    let org_id = rls.tenant_id();
    let result = state
        .report_schedule_repo
        .delete_scoped(&mut **rls.conn(), id, org_id)
        .await;
    rls.release().await;
    match result {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new(
                "SCHEDULE_NOT_FOUND",
                "Schedule not found",
            )),
        )),
        Err(e) => {
            tracing::error!(error = %e, schedule_id = %id, "Failed to delete report schedule");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to delete schedule")),
            ))
        }
    }
}

/// Queue an immediate run of a report schedule. The report worker generates
/// the file and e-mails the recipients; the new execution appears in the
/// schedule's history as `pending` until then.
#[utoipa::path(
    post,
    path = "/api/v1/reports/schedules/{id}/run",
    tag = "reports",
    params(("id" = Uuid, Path, description = "Schedule ID")),
    responses(
        (status = 202, description = "Run queued", body = ReportExecution),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden - manager role required", body = ErrorResponse),
        (status = 404, description = "Schedule not found", body = ErrorResponse),
    )
)]
pub async fn run_schedule_now(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, Json<ReportExecution>), (StatusCode, Json<ErrorResponse>)> {
    if let Err(e) = require_manager_role(&rls) {
        rls.release().await;
        return Err(e);
    }
    let org_id = rls.tenant_id();
    let result = state
        .report_schedule_repo
        .queue_run_scoped(&mut **rls.conn(), id, org_id)
        .await;
    rls.release().await;
    match result {
        Ok(Some(execution)) => Ok((StatusCode::ACCEPTED, Json(execution))),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new(
                "SCHEDULE_NOT_FOUND",
                "Schedule not found",
            )),
        )),
        Err(e) => {
            tracing::error!(error = %e, schedule_id = %id, "Failed to queue report run");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to queue run")),
            ))
        }
    }
}

//! Reports routes (Epic 55: Advanced Reporting & Analytics).
//!
//! Provides comprehensive reporting endpoints for:
//! - Story 55.1: Fault Statistics Report
//! - Story 55.2: Voting Participation Report
//! - Story 55.3: Occupancy Report
//! - Story 55.4: Consumption Report
//! - Story 55.5: Export Reports to PDF/Excel

use api_core::extractors::{AuthUser, RlsConnection};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use chrono::NaiveDate;
use common::errors::ErrorResponse;
use db::models::{
    ConsumptionAnomaly, ConsumptionSummary, DateRange, FaultStatistics, FaultTrends,
    OccupancySummary, OccupancyTrends, UnitConsumption, UnitOccupancy, UtilityTypeConsumption,
    VoteParticipationDetail, VotingParticipationSummary, YearComparison,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::services::report_generator::{ReportFormat, ReportGenerator, ReportKind, ReportParams};
use crate::services::report_worker::{REPORT_EXPORT_JOB, REPORT_QUEUE};
use crate::state::AppState;

mod schedule_cadence;

pub(crate) use schedule_cadence::{
    compute_next_run_for_schedule, compute_next_run_from_cron, validate_cron_expression,
};

// Report schedule management & execution history (Epic 81) lives in its own
// submodule (watch-module decomposition, 2026-11-29). Re-export its public
// handlers and types so `router()`, OpenAPI path registration, and callers keep
// resolving them at `crate::routes::reports::*` exactly as before the split.
mod schedules;
pub use schedules::*;

// ============================================================================
// Constants
// ============================================================================

/// Maximum row count for synchronous report generation (Story 88.5).
/// Reports with fewer rows than this threshold are generated immediately.
/// Larger reports use async background job processing.
const SYNC_REPORT_ROW_THRESHOLD: i64 = 1000;

// ============================================================================
// Response Types
// ============================================================================

/// Fault statistics report response (Story 55.1).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FaultStatisticsReportResponse {
    pub building_id: Option<Uuid>,
    pub building_name: Option<String>,
    pub date_range: DateRange,
    pub statistics: FaultStatistics,
    pub trends: FaultTrends,
}

/// Voting participation report response (Story 55.2).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct VotingParticipationReportResponse {
    pub building_id: Option<Uuid>,
    pub building_name: Option<String>,
    pub date_range: DateRange,
    pub summary: VotingParticipationSummary,
    pub votes: Vec<VoteParticipationDetail>,
}

/// Occupancy report response (Story 55.3).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct OccupancyReportResponse {
    pub building_id: Option<Uuid>,
    pub building_name: Option<String>,
    pub date_range: DateRange,
    pub summary: OccupancySummary,
    pub by_unit: Vec<UnitOccupancy>,
    pub trends: OccupancyTrends,
}

/// Consumption report response (Story 55.4).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ConsumptionReportResponse {
    pub building_id: Option<Uuid>,
    pub building_name: Option<String>,
    pub date_range: DateRange,
    pub summary: ConsumptionSummary,
    pub by_utility_type: Vec<UtilityTypeConsumption>,
    pub by_unit: Vec<UnitConsumption>,
    pub anomalies: Vec<ConsumptionAnomaly>,
}

/// Export report response (Story 55.5).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ExportReportResponse {
    pub download_url: String,
    pub format: String,
    pub expires_at: String,
}

/// Synchronous export response with inline data (Story 88.5).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SyncExportReportResponse {
    /// Base64-encoded file content for immediate download
    pub data: String,
    /// Suggested filename for the download
    pub filename: String,
    /// MIME type for the content
    pub content_type: String,
    /// Export format used
    pub format: String,
}

// ============================================================================
// Request Types
// ============================================================================

/// Default report date range in days.
const DEFAULT_FAULT_REPORT_DAYS: i64 = 30;
const DEFAULT_VOTING_REPORT_DAYS: i64 = 365;

/// Query parameters for fault statistics report.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct FaultStatisticsQuery {
    /// Organization ID (required for multi-tenant filtering)
    pub organization_id: Uuid,
    /// Building ID (optional, filters to specific building)
    pub building_id: Option<Uuid>,
    /// Start date for report period
    pub from_date: Option<NaiveDate>,
    /// End date for report period
    pub to_date: Option<NaiveDate>,
}

/// Query parameters for voting participation report.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct VotingParticipationQuery {
    /// Organization ID (required for multi-tenant filtering)
    pub organization_id: Uuid,
    /// Building ID (optional, filters to specific building)
    pub building_id: Option<Uuid>,
    /// Start date for report period
    pub from_date: Option<NaiveDate>,
    /// End date for report period
    pub to_date: Option<NaiveDate>,
}

/// Query parameters for occupancy report.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct OccupancyReportQuery {
    /// Organization ID (required for multi-tenant filtering)
    pub organization_id: Uuid,
    /// Building ID (optional, filters to specific building)
    pub building_id: Option<Uuid>,
    /// Year for report
    pub year: i32,
    /// Month (optional, if not provided returns full year)
    pub month: Option<i32>,
    /// Include comparison with previous year
    #[serde(default)]
    pub include_comparison: bool,
}

/// Query parameters for consumption report.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct ConsumptionReportQuery {
    /// Organization ID (required for multi-tenant filtering)
    pub organization_id: Uuid,
    /// Building ID (optional, filters to specific building)
    pub building_id: Option<Uuid>,
    /// Utility type filter (water, electricity, gas, heating)
    pub utility_type: Option<String>,
    /// Start date for report period
    pub from_date: NaiveDate,
    /// End date for report period
    pub to_date: NaiveDate,
    /// Include anomaly detection
    #[serde(default)]
    pub include_anomalies: bool,
}

/// Request for exporting a report.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ExportReportRequest {
    /// Organization ID (required for multi-tenant filtering)
    pub organization_id: Uuid,
    /// Report type to export
    pub report_type: String,
    /// Export format (pdf, excel, csv)
    pub format: String,
    /// Building ID (optional)
    pub building_id: Option<Uuid>,
    /// Start date for report period
    pub from_date: Option<NaiveDate>,
    /// End date for report period
    pub to_date: Option<NaiveDate>,
    /// Additional parameters based on report type
    pub params: Option<serde_json::Value>,
}

// ============================================================================
// Router
// ============================================================================

/// Create reports router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Story 55.1: Fault Statistics Report
        .route("/faults", get(get_fault_statistics_report))
        // Story 55.2: Voting Participation Report
        .route("/voting", get(get_voting_participation_report))
        // Story 55.3: Occupancy Report
        .route("/occupancy", get(get_occupancy_report))
        // Story 55.4: Consumption Report
        .route("/consumption", get(get_consumption_report))
        // Story 55.5: Export Reports (Story 84.1: Background job implementation)
        .route("/export", axum::routing::post(export_report))
        .route("/export/{job_id}/status", get(get_export_job_status))
        // gap-81-1: Create a new report schedule; issue #2324: list schedules
        .route(
            "/schedules",
            axum::routing::post(create_schedule).get(list_schedules),
        )
        // gap-81-1: Update schedule (cron expression, recipients, enabled flag);
        // gap audit 3.1: delete schedule
        .route(
            "/schedules/{id}",
            axum::routing::put(update_schedule).delete(delete_schedule),
        )
        // gap audit 3.1: queue an immediate run
        .route("/schedules/{id}/run", axum::routing::post(run_schedule_now))
        // Epic 81: Story 81.1 — Schedule pause/resume
        .route("/schedules/{id}/pause", axum::routing::put(pause_schedule))
        .route(
            "/schedules/{id}/resume",
            axum::routing::put(resume_schedule),
        )
        // Epic 81: Story 81.2 — Execution history
        .route("/schedules/{id}/executions", get(list_schedule_executions))
        .route("/executions/{id}", get(get_execution))
        .route("/executions/{id}/download", get(get_execution_download_url))
        .route(
            "/executions/{id}/retry",
            axum::routing::post(retry_execution),
        )
}

// ============================================================================
// Helper functions (extracted to `helpers.rs`)
// ============================================================================

mod helpers;

use helpers::{estimate_report_row_count, get_building_name};

// ============================================================================
// Handlers
// ============================================================================

/// Validate date range and return error if invalid.
fn validate_date_range(
    from_date: NaiveDate,
    to_date: NaiveDate,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    if from_date > to_date {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_DATE_RANGE",
                "from_date must be before or equal to to_date",
            )),
        ));
    }
    // Limit range to 5 years max for performance
    let max_days = 365 * 5;
    if (to_date - from_date).num_days() > max_days {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "DATE_RANGE_TOO_LARGE",
                "Date range cannot exceed 5 years",
            )),
        ));
    }
    Ok(())
}

/// Get fault statistics report (Story 55.1).
#[utoipa::path(
    get,
    path = "/api/v1/reports/faults",
    params(FaultStatisticsQuery),
    responses(
        (status = 200, description = "Fault statistics report", body = FaultStatisticsReportResponse),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden", body = ErrorResponse),
    ),
    tag = "Reports"
)]
pub async fn get_fault_statistics_report(
    State(state): State<AppState>,
    _auth: AuthUser,
    mut rls: RlsConnection,
    Query(query): Query<FaultStatisticsQuery>,
) -> Result<Json<FaultStatisticsReportResponse>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: reports expose org-wide / per-unit data (occupancy, consumption)
    // and export jobs; restrict to manager-tier roles (DB-derived via
    // `RlsConnection`), matching the schedule handlers.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to generate reports",
            )),
        ));
    }

    // Get date range (default to last 30 days if not specified)
    let to_date = query
        .to_date
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let from_date = query
        .from_date
        .unwrap_or_else(|| to_date - chrono::Duration::days(DEFAULT_FAULT_REPORT_DAYS));

    // Validate date range
    validate_date_range(from_date, to_date)?;

    // Enforce that the requested organization matches the authenticated tenant
    // (super-admins may query across orgs). Closes a cross-tenant IDOR where a
    // caller could request another org's report by supplying its UUID.
    if !rls.is_super_admin() && query.organization_id != rls.tenant_id() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "organization_id does not match the authenticated tenant",
            )),
        ));
    }

    // Get building name if building_id is provided
    let building_name = get_building_name(&state, &mut rls, query.building_id).await;
    // RLS lookup complete — clear context and return the connection to the pool.
    rls.release().await;

    // Get fault statistics from repository (using organization_id for multi-tenant filtering)
    let statistics = state
        .fault_repo
        .get_statistics(query.organization_id, query.building_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get fault statistics");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get fault statistics",
                )),
            )
        })?;

    // Get monthly trend data
    let monthly_counts = state
        .fault_repo
        .get_monthly_fault_counts(query.organization_id, query.building_id, from_date, to_date)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get monthly fault counts");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get monthly fault counts",
                )),
            )
        })?;

    // Get resolution time trend
    let resolution_time_trend = state
        .fault_repo
        .get_monthly_resolution_times(query.organization_id, query.building_id, from_date, to_date)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get monthly resolution times");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get monthly resolution times",
                )),
            )
        })?;

    // Build response
    let response = FaultStatisticsReportResponse {
        building_id: query.building_id,
        building_name,
        date_range: DateRange {
            from: from_date,
            to: to_date,
        },
        statistics,
        trends: FaultTrends {
            monthly_counts,
            resolution_time_trend,
            category_trend: vec![],
        },
    };

    Ok(Json(response))
}

/// Get voting participation report (Story 55.2).
#[utoipa::path(
    get,
    path = "/api/v1/reports/voting",
    params(VotingParticipationQuery),
    responses(
        (status = 200, description = "Voting participation report", body = VotingParticipationReportResponse),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden", body = ErrorResponse),
    ),
    tag = "Reports"
)]
pub async fn get_voting_participation_report(
    State(state): State<AppState>,
    _auth: AuthUser,
    mut rls: RlsConnection,
    Query(query): Query<VotingParticipationQuery>,
) -> Result<Json<VotingParticipationReportResponse>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: reports expose org-wide / per-unit data (occupancy, consumption)
    // and export jobs; restrict to manager-tier roles (DB-derived via
    // `RlsConnection`), matching the schedule handlers.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to generate reports",
            )),
        ));
    }

    // Get date range (default to last 12 months if not specified)
    let to_date = query
        .to_date
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let from_date = query
        .from_date
        .unwrap_or_else(|| to_date - chrono::Duration::days(DEFAULT_VOTING_REPORT_DAYS));

    // Validate date range
    validate_date_range(from_date, to_date)?;

    // Enforce that the requested organization matches the authenticated tenant
    // (super-admins may query across orgs). Closes a cross-tenant IDOR where a
    // caller could request another org's report by supplying its UUID.
    if !rls.is_super_admin() && query.organization_id != rls.tenant_id() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "organization_id does not match the authenticated tenant",
            )),
        ));
    }

    // Get building name if building_id is provided
    let building_name = get_building_name(&state, &mut rls, query.building_id).await;
    // RLS lookup complete — clear context and return the connection to the pool.
    rls.release().await;

    // Query voting participation data from repository
    let participation_data = state
        .vote_repo
        .get_participation_report(query.organization_id, query.building_id, from_date, to_date)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get voting participation report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get voting participation report",
                )),
            )
        })?;

    // Calculate summary from participation data
    let total_votes = participation_data.len() as i64;
    let votes_with_quorum = participation_data
        .iter()
        .filter(|v| v.quorum_reached)
        .count() as i64;
    let votes_without_quorum = total_votes - votes_with_quorum;
    let total_responses: i64 = participation_data.iter().map(|v| v.response_count).sum();
    let total_eligible: i64 = participation_data.iter().map(|v| v.eligible_count).sum();
    let average_participation_rate = if total_eligible > 0 {
        (total_responses as f64 / total_eligible as f64) * 100.0
    } else {
        0.0
    };

    let response = VotingParticipationReportResponse {
        building_id: query.building_id,
        building_name,
        date_range: DateRange {
            from: from_date,
            to: to_date,
        },
        summary: VotingParticipationSummary {
            total_votes,
            votes_with_quorum,
            votes_without_quorum,
            average_participation_rate,
            total_eligible_voters: total_eligible,
            total_responses,
        },
        votes: participation_data,
    };

    Ok(Json(response))
}

/// Get occupancy report (Story 55.3).
#[utoipa::path(
    get,
    path = "/api/v1/reports/occupancy",
    params(OccupancyReportQuery),
    responses(
        (status = 200, description = "Occupancy report", body = OccupancyReportResponse),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden", body = ErrorResponse),
    ),
    tag = "Reports"
)]
pub async fn get_occupancy_report(
    State(state): State<AppState>,
    _auth: AuthUser,
    mut rls: RlsConnection,
    Query(query): Query<OccupancyReportQuery>,
) -> Result<Json<OccupancyReportResponse>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: reports expose org-wide / per-unit data (occupancy, consumption)
    // and export jobs; restrict to manager-tier roles (DB-derived via
    // `RlsConnection`), matching the schedule handlers.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to generate reports",
            )),
        ));
    }

    // Validate month if provided
    if let Some(month) = query.month {
        if !(1..=12).contains(&month) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "INVALID_MONTH",
                    "Month must be between 1 and 12",
                )),
            ));
        }
    }

    // Calculate date range
    let from_date = NaiveDate::from_ymd_opt(query.year, query.month.unwrap_or(1) as u32, 1)
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let to_date = if let Some(month) = query.month {
        // Last day of the specified month
        let next_month = if month == 12 {
            NaiveDate::from_ymd_opt(query.year + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(query.year, (month + 1) as u32, 1)
        };
        next_month
            .map(|d| d - chrono::Duration::days(1))
            .unwrap_or(from_date)
    } else {
        // Last day of the year
        NaiveDate::from_ymd_opt(query.year, 12, 31).unwrap_or(from_date)
    };

    // Enforce that the requested organization matches the authenticated tenant
    // (super-admins may query across orgs). Closes a cross-tenant IDOR where a
    // caller could request another org's report by supplying its UUID.
    if !rls.is_super_admin() && query.organization_id != rls.tenant_id() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "organization_id does not match the authenticated tenant",
            )),
        ));
    }

    // Get building name if building_id is provided
    let building_name = get_building_name(&state, &mut rls, query.building_id).await;
    // RLS lookup complete — clear context and return the connection to the pool.
    rls.release().await;

    // Query occupancy data from person_month repository
    let occupancy_data = state
        .person_month_repo
        .get_occupancy_report(query.organization_id, query.building_id, from_date, to_date)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get occupancy report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get occupancy report",
                )),
            )
        })?;

    // Build year-over-year comparison if requested
    let year_over_year_comparison = if query.include_comparison {
        let prev_from = NaiveDate::from_ymd_opt(query.year - 1, query.month.unwrap_or(1) as u32, 1)
            .unwrap_or(from_date);
        let prev_to = NaiveDate::from_ymd_opt(
            query.year - 1,
            query.month.unwrap_or(12) as u32,
            if query.month.is_some() { 28 } else { 31 },
        )
        .unwrap_or(to_date);

        let prev_data = state
            .person_month_repo
            .get_occupancy_report(query.organization_id, query.building_id, prev_from, prev_to)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "Failed to get prior-year occupancy report");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to get prior-year occupancy report",
                    )),
                )
            })?;

        let current_total = occupancy_data.summary.total_person_months;
        let previous_total = prev_data.summary.total_person_months;
        let change_percentage = if previous_total > 0 {
            ((current_total - previous_total) as f64 / previous_total as f64) * 100.0
        } else {
            0.0
        };

        Some(YearComparison {
            current_year: query.year,
            previous_year: query.year - 1,
            current_total,
            previous_total,
            change_percentage,
        })
    } else {
        None
    };

    let response = OccupancyReportResponse {
        building_id: query.building_id,
        building_name,
        date_range: DateRange {
            from: from_date,
            to: to_date,
        },
        summary: occupancy_data.summary,
        by_unit: occupancy_data.by_unit,
        trends: OccupancyTrends {
            monthly_total: occupancy_data.monthly_totals,
            year_over_year_comparison,
        },
    };

    Ok(Json(response))
}

/// Get consumption report (Story 55.4).
#[utoipa::path(
    get,
    path = "/api/v1/reports/consumption",
    params(ConsumptionReportQuery),
    responses(
        (status = 200, description = "Consumption report", body = ConsumptionReportResponse),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden", body = ErrorResponse),
    ),
    tag = "Reports"
)]
pub async fn get_consumption_report(
    State(state): State<AppState>,
    _auth: AuthUser,
    mut rls: RlsConnection,
    Query(query): Query<ConsumptionReportQuery>,
) -> Result<Json<ConsumptionReportResponse>, (StatusCode, Json<ErrorResponse>)> {
    // RBAC: reports expose org-wide / per-unit data (occupancy, consumption)
    // and export jobs; restrict to manager-tier roles (DB-derived via
    // `RlsConnection`), matching the schedule handlers.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to generate reports",
            )),
        ));
    }

    // Validate date range
    validate_date_range(query.from_date, query.to_date)?;

    // Validate utility type if provided
    if let Some(ref utility_type) = query.utility_type {
        let valid_types = ["water", "electricity", "gas", "heating"];
        if !valid_types.contains(&utility_type.to_lowercase().as_str()) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "INVALID_UTILITY_TYPE",
                    "Utility type must be water, electricity, gas, or heating",
                )),
            ));
        }
    }

    // Enforce that the requested organization matches the authenticated tenant
    // (super-admins may query across orgs). Closes a cross-tenant IDOR where a
    // caller could request another org's report by supplying its UUID.
    if !rls.is_super_admin() && query.organization_id != rls.tenant_id() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "organization_id does not match the authenticated tenant",
            )),
        ));
    }

    // Get building name if building_id is provided
    let building_name = get_building_name(&state, &mut rls, query.building_id).await;
    // RLS lookup complete — clear context and return the connection to the pool.
    rls.release().await;

    // Query consumption data from meter repository
    let consumption_data = state
        .meter_repo
        .get_consumption_report(
            query.organization_id,
            query.building_id,
            query.utility_type.as_deref(),
            query.from_date,
            query.to_date,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get consumption report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DB_ERROR",
                    "Failed to get consumption report",
                )),
            )
        })?;

    // Get anomalies if requested
    let anomalies = if query.include_anomalies {
        state
            .meter_repo
            .detect_consumption_anomalies(
                query.organization_id,
                query.building_id,
                query.from_date,
                query.to_date,
            )
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "Failed to detect consumption anomalies");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "DB_ERROR",
                        "Failed to detect consumption anomalies",
                    )),
                )
            })?
    } else {
        vec![]
    };

    let response = ConsumptionReportResponse {
        building_id: query.building_id,
        building_name,
        date_range: DateRange {
            from: query.from_date,
            to: query.to_date,
        },
        summary: consumption_data.summary,
        by_utility_type: consumption_data.by_utility_type,
        by_unit: consumption_data.by_unit,
        anomalies,
    };

    Ok(Json(response))
}

/// Export job status response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ExportJobStatusResponse {
    pub job_id: Uuid,
    pub status: String,
    pub download_url: Option<String>,
    pub expires_at: Option<String>,
    pub error_message: Option<String>,
    pub progress_percent: Option<i32>,
}

/// Export report response union type for OpenAPI (Story 88.5).
///
/// This enum represents the two possible response types:
/// - Async: Returns job ID for large reports (202 Accepted)
/// - Sync: Returns inline data for small reports (200 OK)
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum ExportReportResponseUnion {
    /// Async response with job tracking URL
    Async(ExportReportResponse),
    /// Sync response with inline data
    Sync(SyncExportReportResponse),
}

/// Export report to PDF/Excel/CSV (Story 55.5 + Story 88.5).
///
/// For small reports (< 1000 rows), generates synchronously and returns inline data.
/// For large reports, creates a background job and returns a tracking URL.
///
/// The decision is made based on estimated row count:
/// - Faults: Total fault count for organization
/// - Voting: Number of votes in date range
/// - Occupancy: Number of units
/// - Consumption: Number of meters
#[utoipa::path(
    post,
    path = "/api/v1/reports/export",
    request_body = ExportReportRequest,
    responses(
        (status = 200, description = "Report generated synchronously (small report)", body = SyncExportReportResponse),
        (status = 202, description = "Report export job created (large report)", body = ExportReportResponse),
        (status = 400, description = "Invalid request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    ),
    tag = "Reports"
)]
pub async fn export_report(
    State(state): State<AppState>,
    auth: AuthUser,
    mut rls: RlsConnection,
    Json(req): Json<ExportReportRequest>,
) -> Result<(StatusCode, Json<ExportReportResponseUnion>), (StatusCode, Json<ErrorResponse>)> {
    // RBAC: reports expose org-wide / per-unit data (occupancy, consumption)
    // and export jobs; restrict to manager-tier roles (DB-derived via
    // `RlsConnection`), matching the schedule handlers.
    if !rls.role().is_manager() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "Manager role or above required to generate reports",
            )),
        ));
    }

    // Validate format
    let format = req.format.to_lowercase();
    if !["pdf", "excel", "csv"].contains(&format.as_str()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_FORMAT",
                "Format must be pdf, excel, or csv",
            )),
        ));
    }

    // Validate report type
    let report_type = req.report_type.to_lowercase();
    if !["faults", "voting", "occupancy", "consumption"].contains(&report_type.as_str()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_REPORT_TYPE",
                "Report type must be faults, voting, occupancy, or consumption",
            )),
        ));
    }

    // Enforce that the requested organization matches the authenticated tenant
    // (super-admins may export across orgs). Closes a cross-tenant IDOR where a
    // caller could export another org's data by supplying its UUID (#832).
    // Mirrors get_fault_statistics_report and the other report handlers.
    if !rls.is_super_admin() && req.organization_id != rls.tenant_id() {
        rls.release().await;
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "organization_id does not match the authenticated tenant",
            )),
        ));
    }
    rls.release().await;

    // Story 88.5: Estimate row count to decide sync vs async processing.
    // A DB error here must surface as a 500 — not be silently treated as a
    // zero-row (and therefore "small"/inline) report.
    let estimated_rows = estimate_report_row_count(
        &state.db,
        &report_type,
        req.organization_id,
        req.building_id,
        req.from_date,
        req.to_date,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, report_type = %report_type, "Failed to estimate report row count");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "DB_ERROR",
                "Failed to estimate report size",
            )),
        )
    })?;

    tracing::debug!(
        report_type = %report_type,
        estimated_rows = %estimated_rows,
        threshold = %SYNC_REPORT_ROW_THRESHOLD,
        "Estimating report size for sync/async decision"
    );

    let kind = ReportKind::parse(&report_type).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_REPORT_TYPE",
                "Report type must be faults, voting, occupancy, or consumption",
            )),
        )
    })?;
    let report_format = ReportFormat::parse(&format).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_FORMAT",
                "Format must be pdf, excel, or csv",
            )),
        )
    })?;
    let params = ReportParams::new(
        kind,
        req.organization_id,
        req.building_id,
        req.from_date,
        req.to_date,
    );

    // Story 88.5: small reports are generated inline in any format. Large
    // ones go to the report worker, which needs file storage — without it the
    // report is generated inline too rather than queued for a worker that
    // could never store the result.
    if estimated_rows < SYNC_REPORT_ROW_THRESHOLD || state.storage_service.is_none() {
        return generate_inline(&state, &params, report_format).await;
    }

    // Build job payload with all export parameters (consumed by
    // services::report_worker::ReportExportPayload).
    let job_payload = serde_json::json!({
        "report_type": report_type,
        "format": format,
        "organization_id": req.organization_id,
        "building_id": req.building_id,
        "from_date": req.from_date,
        "to_date": req.to_date,
        "params": req.params,
        "requested_by": auth.user_id,
    });

    let job_result = state
        .operations_repo
        .create_background_job(
            // Ignored by the repository: the row gets a DB-generated id.
            Uuid::new_v4(),
            REPORT_EXPORT_JOB.to_string(),
            REPORT_QUEUE.to_string(),
            job_payload,
            Some(req.organization_id),
            Some(auth.user_id),
        )
        .await;

    match job_result {
        Ok(job) => {
            // Track the id of the row that was actually inserted.
            let job_id = job.id;
            tracing::info!(
                job_id = %job_id,
                report_type = %report_type,
                format = %format,
                estimated_rows = %estimated_rows,
                organization_id = %req.organization_id,
                "Report export job created for large report"
            );

            let download_url = format!("/api/v1/reports/export/{}/status", job_id);
            let expires_at = (chrono::Utc::now() + chrono::Duration::hours(24)).to_rfc3339();

            Ok((
                StatusCode::ACCEPTED,
                Json(ExportReportResponseUnion::Async(ExportReportResponse {
                    download_url,
                    format,
                    expires_at,
                })),
            ))
        }
        Err(e) => {
            // Queueing failed: generate inline instead of failing the request.
            tracing::error!(error = %e, "Failed to create report export job; generating inline");
            generate_inline(&state, &params, report_format).await
        }
    }
}

/// Generate a report in the request and return it base64-encoded.
async fn generate_inline(
    state: &AppState,
    params: &ReportParams,
    format: ReportFormat,
) -> Result<(StatusCode, Json<ExportReportResponseUnion>), (StatusCode, Json<ErrorResponse>)> {
    use base64::{engine::general_purpose::STANDARD, Engine};

    let report = ReportGenerator::from_pool(state.db.clone())
        .generate(params, format)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, report_type = params.kind.as_str(), "Report generation failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "REPORT_GENERATION_FAILED",
                    "Failed to generate report",
                )),
            )
        })?;

    Ok((
        StatusCode::OK,
        Json(ExportReportResponseUnion::Sync(SyncExportReportResponse {
            data: STANDARD.encode(&report.bytes),
            filename: report.file_name,
            content_type: report.content_type.to_string(),
            format: format.as_str().to_string(),
        })),
    ))
}

/// Path parameter for export job ID.
#[derive(Debug, Deserialize, IntoParams)]
pub struct ExportJobPath {
    /// The job ID returned from export request
    pub job_id: Uuid,
}

/// Get export job status (Story 84.1).
///
/// Poll this endpoint to check the status of an export job.
/// When completed, the response includes a download URL.
#[utoipa::path(
    get,
    path = "/api/v1/reports/export/{job_id}/status",
    params(ExportJobPath),
    responses(
        (status = 200, description = "Job status retrieved", body = ExportJobStatusResponse),
        (status = 404, description = "Job not found", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    ),
    tag = "Reports"
)]
pub async fn get_export_job_status(
    State(state): State<AppState>,
    _auth: AuthUser,
    mut rls: RlsConnection,
    axum::extract::Path(path): axum::extract::Path<ExportJobPath>,
) -> Result<Json<ExportJobStatusResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Get job from repository
    let job = state
        .operations_repo
        .get_background_job(path.job_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, job_id = %path.job_id, "Failed to get export job");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DB_ERROR", "Failed to get job status")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new("JOB_NOT_FOUND", "Export job not found")),
            )
        })?;

    // Scope the job to the caller's tenant: export jobs record their org_id
    // (set from the export request), so only members of that org — or
    // super-admins — may read the status and download URL. Closes a
    // cross-tenant IDOR (#832). Return 404 to avoid leaking the existence of
    // another org's job.
    if !rls.is_super_admin() && job.org_id != Some(rls.tenant_id()) {
        rls.release().await;
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("JOB_NOT_FOUND", "Export job not found")),
        ));
    }
    rls.release().await;

    // Map job status to response
    let status = match job.status {
        db::models::infrastructure::BackgroundJobStatus::Pending => "pending",
        db::models::infrastructure::BackgroundJobStatus::Scheduled => "scheduled",
        db::models::infrastructure::BackgroundJobStatus::Running => "running",
        db::models::infrastructure::BackgroundJobStatus::Completed => "completed",
        db::models::infrastructure::BackgroundJobStatus::Failed => "failed",
        db::models::infrastructure::BackgroundJobStatus::Retrying => "retrying",
        db::models::infrastructure::BackgroundJobStatus::Cancelled => "cancelled",
        db::models::infrastructure::BackgroundJobStatus::TimedOut => "timed_out",
    };

    // The report worker stores the file and records its `file_key`; mint a
    // short-lived presigned URL for it on every poll.
    let file_key = job
        .result
        .as_ref()
        .and_then(|r| r.get("file_key").and_then(|v| v.as_str()).map(String::from));
    let download_url = match (file_key, state.storage_service.as_ref()) {
        (Some(key), Some(storage)) => {
            match storage.generate_presigned_download_url(&key, None).await {
                Ok(presigned) => Some(presigned.url),
                Err(e) => {
                    tracing::error!(error = %e, job_id = %job.id, "Failed to presign report download");
                    None
                }
            }
        }
        _ => None,
    };

    // Calculate progress based on status
    let progress_percent = match job.status {
        db::models::infrastructure::BackgroundJobStatus::Pending => Some(0),
        db::models::infrastructure::BackgroundJobStatus::Running => Some(50),
        db::models::infrastructure::BackgroundJobStatus::Completed => Some(100),
        db::models::infrastructure::BackgroundJobStatus::Failed => None,
        _ => Some(25),
    };

    // Calculate expiration (24 hours from completion)
    let expires_at = job
        .completed_at
        .map(|completed| (completed + chrono::Duration::hours(24)).to_rfc3339());

    Ok(Json(ExportJobStatusResponse {
        job_id: job.id,
        status: status.to_string(),
        download_url,
        expires_at,
        error_message: job.error_message,
        progress_percent,
    }))
}

//! Portfolio Analytics routes (Epic 140).
//! Multi-Property Portfolio Analytics with benchmarking, KPIs, and trend analysis.

use crate::routes::pagination::clamp_limit;
use crate::state::AppState;
use api_core::extractors::{AuthUser, TenantAuthUser};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::NaiveDate;
use common::errors::{AppError, ErrorResponse};
use db::models::portfolio_analytics::{
    AcknowledgeAlert, AggregationPeriod, CreateAlertRule, CreatePortfolioBenchmark,
    CreatePropertyComparison, CreatePropertyMetrics, RecordTrend, ResolveAlert, UpdateAlertRule,
    UpdatePortfolioBenchmark,
};
use serde::Deserialize;
use serde_json::json;
use utoipa::IntoParams;
use uuid::Uuid;

type ApiResult<T> = Result<T, (StatusCode, Json<ErrorResponse>)>;

/// Client-safe text for a repository error. Database / internal / upstream
/// failures (and raw SQLx errors) carry driver detail such as SQL, constraint
/// and column names, so they are logged here and replaced with an opaque
/// message; domain errors (not found, bad request, conflict, ...) keep their
/// own text.
fn safe_error_message(e: &(dyn std::error::Error + 'static)) -> String {
    match e.downcast_ref::<AppError>() {
        Some(AppError::Database(_) | AppError::Internal(_) | AppError::ExternalService(_))
        | None => {
            tracing::error!(error = %e, "portfolio analytics repository call failed");
            "Internal server error".to_string()
        }
        Some(other) => other.to_string(),
    }
}

/// Helper to serialize a value to JSON.
fn to_json_value<T: serde::Serialize>(value: T) -> ApiResult<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&format!(
                "Failed to serialize: {}",
                e
            ))),
        )
    })
}

/// Manager-class role (membership role via `TenantAuthUser`) for every
/// analytics configuration / metrics mutation.
fn require_manager(user: &AuthUser) -> ApiResult<()> {
    if user.role.is_some_and(|r| r.is_manager()) {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::forbidden(
                "Manager role required for this action",
            )),
        ))
    }
}

/// 404 unless every body-supplied building belongs to the caller's org.
async fn verify_buildings(
    s: &AppState,
    org_id: Uuid,
    building_ids: impl IntoIterator<Item = Uuid>,
) -> ApiResult<()> {
    for building_id in building_ids {
        let owned = s
            .building_repo
            .belongs_to_organization(building_id, org_id)
            .await
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::internal_error(&safe_error_message(&e))),
                )
            })?;
        if !owned {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::not_found("Building not found")),
            ));
        }
    }
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new()
        // Portfolio Summary
        .route("/summary", get(get_portfolio_summary))
        // Benchmarks
        .route("/benchmarks", get(list_benchmarks))
        .route("/benchmarks", post(create_benchmark))
        .route("/benchmarks/{id}", get(get_benchmark))
        .route("/benchmarks/{id}", put(update_benchmark))
        .route("/benchmarks/{id}", delete(delete_benchmark))
        // Property Metrics
        .route("/properties/metrics", get(list_property_metrics))
        .route("/properties/metrics", post(upsert_property_metrics))
        .route(
            "/properties/{building_id}/metrics",
            get(get_property_metrics),
        )
        // Portfolio Metrics
        .route("/metrics", get(get_portfolio_metrics))
        .route("/metrics/calculate", post(calculate_portfolio_metrics))
        // Property Comparisons
        .route("/comparisons", get(list_comparisons))
        .route("/comparisons", post(create_comparison))
        .route("/comparisons/{id}", get(get_comparison))
        .route("/comparisons/{id}", delete(delete_comparison))
        // Trends
        .route("/trends", get(get_trends))
        .route("/trends", post(record_trend))
        // Alert Rules
        .route("/alerts/rules", get(list_alert_rules))
        .route("/alerts/rules", post(create_alert_rule))
        .route("/alerts/rules/{id}", get(get_alert_rule))
        .route("/alerts/rules/{id}", put(update_alert_rule))
        .route("/alerts/rules/{id}", delete(delete_alert_rule))
        // Alerts
        .route("/alerts", get(list_alerts))
        .route("/alerts/stats", get(get_alert_stats))
        .route("/alerts/{id}", get(get_alert))
        .route("/alerts/{id}/acknowledge", post(acknowledge_alert))
        .route("/alerts/{id}/resolve", post(resolve_alert))
}

// =============================================================================
// PORTFOLIO SUMMARY
// =============================================================================

async fn get_portfolio_summary(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .get_portfolio_summary(org_id)
        .await
    {
        Ok(summary) => Ok(Json(to_json_value(summary)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// BENCHMARKS
// =============================================================================

async fn list_benchmarks(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s.portfolio_analytics_repo.list_benchmarks(org_id).await {
        Ok(benchmarks) => Ok(Json(json!({ "benchmarks": benchmarks }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn create_benchmark(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CreatePortfolioBenchmark>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .create_benchmark(org_id, req)
        .await
    {
        Ok(benchmark) => Ok(Json(to_json_value(benchmark)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn get_benchmark(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s.portfolio_analytics_repo.get_benchmark(id, org_id).await {
        Ok(Some(benchmark)) => Ok(Json(to_json_value(benchmark)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Benchmark not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn update_benchmark(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdatePortfolioBenchmark>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .update_benchmark(id, org_id, req)
        .await
    {
        Ok(Some(benchmark)) => Ok(Json(to_json_value(benchmark)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Benchmark not found")),
        )),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn delete_benchmark(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .delete_benchmark(id, org_id)
        .await
    {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Benchmark not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// PROPERTY METRICS
// =============================================================================

#[derive(Debug, Deserialize, IntoParams)]
struct PropertyMetricsQuery {
    building_id: Option<Uuid>,
    period_type: Option<AggregationPeriod>,
    /// Page size. Defaults to 50, clamped into `1..=100` at the handler
    /// boundary so a hostile `?limit=1000000` can never reach SQL as an
    /// unbounded `LIMIT`. Page past the cap with `offset`.
    limit: Option<i64>,
    /// Row offset for pagination. Defaults to 0, floored at 0.
    offset: Option<i64>,
}

async fn list_property_metrics(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<PropertyMetricsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    // Clamp the page window at the boundary. Previously the repo hard-coded
    // `LIMIT 100` with no offset, silently truncating any org with >100 metric
    // rows and giving clients no way to page or detect the truncation.
    let limit = clamp_limit(query.limit, 50);
    let offset = query.offset.unwrap_or(0).max(0);

    let total_count = match s
        .portfolio_analytics_repo
        .count_property_metrics(org_id, query.building_id, query.period_type.clone())
        .await
    {
        Ok(total) => total,
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::internal_error(&safe_error_message(&e))),
            ));
        }
    };

    match s
        .portfolio_analytics_repo
        .list_property_metrics(org_id, query.building_id, query.period_type, limit, offset)
        .await
    {
        // Additive response: the `metrics` array is unchanged for existing
        // consumers; `total_count`/`limit`/`offset` are new fields.
        Ok(metrics) => Ok(Json(json!({
            "metrics": metrics,
            "total_count": total_count,
            "limit": limit,
            "offset": offset,
        }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn upsert_property_metrics(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CreatePropertyMetrics>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    // Building ownership is enforced by the repo (`WHERE EXISTS ... org`, #2946),
    // which answers 400 for a foreign building.

    match s
        .portfolio_analytics_repo
        .upsert_property_metrics(org_id, req)
        .await
    {
        Ok(metrics) => Ok(Json(to_json_value(metrics)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
struct GetPropertyMetricsQuery {
    period_start: NaiveDate,
    period_end: NaiveDate,
}

async fn get_property_metrics(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(building_id): Path<Uuid>,
    Query(query): Query<GetPropertyMetricsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .get_property_metrics(org_id, building_id, query.period_start, query.period_end)
        .await
    {
        Ok(Some(metrics)) => Ok(Json(to_json_value(metrics)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Metrics not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// PORTFOLIO METRICS
// =============================================================================

#[derive(Debug, Deserialize, IntoParams)]
struct PortfolioMetricsQuery {
    period_start: NaiveDate,
    period_end: NaiveDate,
}

async fn get_portfolio_metrics(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<PortfolioMetricsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .get_portfolio_metrics(org_id, query.period_start, query.period_end)
        .await
    {
        Ok(Some(metrics)) => Ok(Json(to_json_value(metrics)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Portfolio metrics not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct CalculateMetricsRequest {
    period_start: NaiveDate,
    period_end: NaiveDate,
    #[serde(default = "default_period")]
    period_type: AggregationPeriod,
}

fn default_period() -> AggregationPeriod {
    AggregationPeriod::Monthly
}

async fn calculate_portfolio_metrics(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CalculateMetricsRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .calculate_portfolio_metrics(org_id, req.period_start, req.period_end, req.period_type)
        .await
    {
        Ok(metrics) => Ok(Json(to_json_value(metrics)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// PROPERTY COMPARISONS
// =============================================================================

#[derive(Debug, Deserialize, IntoParams)]
struct ComparisonListQuery {
    #[serde(default)]
    saved_only: bool,
}

async fn list_comparisons(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<ComparisonListQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .list_comparisons(org_id, query.saved_only)
        .await
    {
        Ok(comparisons) => Ok(Json(json!({ "comparisons": comparisons }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn create_comparison(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CreatePropertyComparison>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    verify_buildings(&s, org_id, req.building_ids.iter().copied()).await?;

    let user_id = user.user_id;

    match s
        .portfolio_analytics_repo
        .create_comparison(org_id, user_id, req)
        .await
    {
        Ok(comparison) => Ok(Json(to_json_value(comparison)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn get_comparison(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s.portfolio_analytics_repo.get_comparison(id, org_id).await {
        Ok(Some(comparison)) => Ok(Json(to_json_value(comparison)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Comparison not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn delete_comparison(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .delete_comparison(id, org_id)
        .await
    {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Comparison not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// TRENDS
// =============================================================================

#[derive(Debug, Deserialize, IntoParams)]
struct TrendsQuery {
    metric_name: String,
    building_id: Option<Uuid>,
    from_date: Option<NaiveDate>,
    to_date: Option<NaiveDate>,
}

async fn get_trends(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<TrendsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .get_trends(
            org_id,
            &query.metric_name,
            query.building_id,
            query.from_date,
            query.to_date,
        )
        .await
    {
        Ok(trends) => Ok(Json(json!({ "trends": trends }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn record_trend(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<RecordTrend>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    verify_buildings(&s, org_id, req.building_id).await?;

    // Reject metric names outside the catalog up front. The NOT VALID FK
    // `portfolio_trends_metric_name_fkey` (migration 00255) otherwise fails the
    // insert with a raw Postgres constraint-violation string (SQLSTATE 23503),
    // which the generic error arm below would echo back verbatim — leaking the
    // table/constraint names and telling the caller nothing actionable (#4075).
    if s.portfolio_analytics_repo
        .get_metric_catalog_entry(&req.metric_name)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::internal_error(&safe_error_message(&e))),
            )
        })?
        .is_none()
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "UNKNOWN_METRIC",
                format!(
                    "metric_name '{}' is not in the portfolio metric catalog",
                    req.metric_name
                ),
            )),
        ));
    }

    match s.portfolio_analytics_repo.record_trend(org_id, req).await {
        Ok(trend) => Ok(Json(to_json_value(trend)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// ALERT RULES
// =============================================================================

#[derive(Debug, Deserialize, IntoParams)]
struct AlertRulesQuery {
    #[serde(default)]
    active_only: bool,
}

async fn list_alert_rules(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<AlertRulesQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .list_alert_rules(org_id, query.active_only)
        .await
    {
        Ok(rules) => Ok(Json(json!({ "rules": rules }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn create_alert_rule(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(req): Json<CreateAlertRule>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    verify_buildings(&s, org_id, req.building_id).await?;

    match s
        .portfolio_analytics_repo
        .create_alert_rule(org_id, req)
        .await
    {
        Ok(rule) => Ok(Json(to_json_value(rule)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn get_alert_rule(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s.portfolio_analytics_repo.get_alert_rule(id, org_id).await {
        Ok(Some(rule)) => Ok(Json(to_json_value(rule)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Alert rule not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn update_alert_rule(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateAlertRule>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .update_alert_rule(id, org_id, req)
        .await
    {
        Ok(Some(rule)) => Ok(Json(to_json_value(rule)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Alert rule not found")),
        )),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn delete_alert_rule(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .delete_alert_rule(id, org_id)
        .await
    {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Alert rule not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

// =============================================================================
// ALERTS
// =============================================================================

#[derive(Debug, Deserialize, IntoParams)]
struct AlertsQuery {
    #[serde(default)]
    unread_only: bool,
    #[serde(default)]
    unresolved_only: bool,
    #[serde(default = "default_alert_limit")]
    limit: i32,
}

fn default_alert_limit() -> i32 {
    50
}

async fn list_alerts(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(query): Query<AlertsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .list_alerts(
            org_id,
            query.unread_only,
            query.unresolved_only,
            query.limit,
        )
        .await
    {
        Ok(alerts) => Ok(Json(json!({ "alerts": alerts }))),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn get_alert_stats(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s.portfolio_analytics_repo.get_alert_stats(org_id).await {
        Ok(stats) => Ok(Json(to_json_value(stats)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn get_alert(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s.portfolio_analytics_repo.get_alert(id, org_id).await {
        Ok(Some(alert)) => Ok(Json(to_json_value(alert)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Alert not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn acknowledge_alert(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<AcknowledgeAlert>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    match s
        .portfolio_analytics_repo
        .acknowledge_alert(id, org_id, req.is_read)
        .await
    {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Alert not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn resolve_alert(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<ResolveAlert>,
) -> ApiResult<StatusCode> {
    require_manager(&user)?;
    let org_id = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;

    let user_id = user.user_id;

    match s
        .portfolio_analytics_repo
        .resolve_alert(id, org_id, user_id, req.resolution_notes)
        .await
    {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Alert not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

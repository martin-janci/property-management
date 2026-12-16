//! Owner Investment Analytics routes (Epic 74).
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
use db::models::owner_analytics::{
    AddComparableProperty, CalculateROIRequest, CreateAutoApprovalRule, CreatePropertyValuation,
    ExpenseRequestsQuery, OwnerPropertiesQuery, PortfolioComparisonRequest, ReviewExpenseRequest,
    SubmitExpenseForApproval, UpdateAutoApprovalRule, ValueHistoryQuery,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

type ApiResult<T> = Result<T, (StatusCode, Json<ErrorResponse>)>;

/// Client-safe text for a repository error. Database / internal / upstream
/// failures carry driver detail (SQL, constraint and column names), so they
/// are logged here and replaced with an opaque message; domain errors
/// (not found, bad request, conflict, ...) keep their own text.
fn safe_error_message(e: &AppError) -> String {
    match e {
        AppError::Database(_) | AppError::Internal(_) | AppError::ExternalService(_) => {
            tracing::error!(error = %e, "owner analytics repository call failed");
            "Internal server error".to_string()
        }
        other => other.to_string(),
    }
}

/// Manager-class role, read from the caller's membership (`TenantAuthUser`),
/// for the mutations of this module.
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

/// Serialize a value to `serde_json::Value`, mapping failures to a 500 response.
fn to_json_value<T: Serialize>(value: T) -> ApiResult<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&format!(
                "Failed to serialize response: {e}"
            ))),
        )
    })
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/units/{unit_id}/valuation", get(get_unit_valuation))
        .route("/units/{unit_id}/valuation", post(create_valuation))
        .route(
            "/valuations/{valuation_id}",
            get(get_valuation_with_comparables),
        )
        .route(
            "/valuations/{valuation_id}/comparables",
            post(add_comparable),
        )
        .route("/units/{unit_id}/value-history", get(get_value_history))
        .route("/units/{unit_id}/value-trend", get(get_value_trend))
        .route("/units/{unit_id}/roi", post(calculate_roi))
        .route("/units/{unit_id}/cash-flow", get(get_cash_flow_breakdown))
        .route("/units/{unit_id}/roi-dashboard", get(get_roi_dashboard))
        .route("/portfolio", get(get_portfolio_summary))
        .route("/portfolio/compare", post(compare_properties))
        .route("/expense-rules", get(list_auto_approval_rules))
        .route("/expense-rules", post(create_auto_approval_rule))
        .route("/expense-rules/{id}", put(update_auto_approval_rule))
        .route("/expense-rules/{id}", delete(delete_auto_approval_rule))
        .route("/expenses/submit", post(submit_expense))
        .route("/expenses", get(list_expense_requests))
        .route("/expenses/{id}/review", post(review_expense))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ValueHistoryParams {
    pub limit: Option<i32>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct CashFlowParams {
    pub from_date: NaiveDate,
    pub to_date: NaiveDate,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ROIDashboardParams {
    pub from_date: NaiveDate,
    pub to_date: NaiveDate,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct PortfolioParams {
    pub owner_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateValuationRequest {
    pub organization_id: Uuid,
    #[serde(flatten)]
    pub data: CreatePropertyValuation,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CalculateROIWithOrg {
    pub organization_id: Uuid,
    #[serde(flatten)]
    pub data: CalculateROIRequest,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateRuleRequest {
    pub organization_id: Uuid,
    #[serde(flatten)]
    pub data: CreateAutoApprovalRule,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubmitExpenseRequest {
    pub organization_id: Uuid,
    #[serde(flatten)]
    pub data: SubmitExpenseForApproval,
}

async fn get_unit_valuation(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(uid): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.get_latest_valuation(uid, org).await {
        Ok(Some(v)) => Ok(Json(to_json_value(v)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn create_valuation(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(uid): Path<Uuid>,
    Json(mut r): Json<CreateValuationRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    // The path unit is authoritative; the repo then checks it is in our org.
    r.data.unit_id = uid;
    // Derive the org from the authenticated session, never trust the body.
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.create_valuation(org, r.data).await {
        Ok(v) => Ok(Json(to_json_value(v)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn get_valuation_with_comparables(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(vid): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .get_valuation_with_comparables(vid, org)
        .await
    {
        Ok(Some(v)) => Ok(Json(to_json_value(v)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn add_comparable(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(vid): Path<Uuid>,
    Json(r): Json<AddComparableProperty>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.add_comparable(vid, org, r).await {
        Ok(c) => Ok(Json(to_json_value(c)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn get_value_history(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(uid): Path<Uuid>,
    Query(p): Query<ValueHistoryParams>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .get_value_history(
            org,
            ValueHistoryQuery {
                unit_id: uid,
                limit: p.limit,
            },
        )
        .await
    {
        Ok(h) => Ok(Json(to_json_value(h)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn get_value_trend(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(uid): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.get_value_trend(uid, org).await {
        Ok(Some(t)) => Ok(Json(to_json_value(t)?)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found("Not found")),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn calculate_roi(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(_uid): Path<Uuid>,
    Json(r): Json<CalculateROIWithOrg>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.calculate_roi(org, r.data).await {
        Ok(roi) => Ok(Json(to_json_value(roi)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn get_cash_flow_breakdown(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(uid): Path<Uuid>,
    Query(p): Query<CashFlowParams>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .get_cash_flow_breakdown(uid, org, p.from_date, p.to_date)
        .await
    {
        Ok(cf) => Ok(Json(to_json_value(cf)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn get_roi_dashboard(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(uid): Path<Uuid>,
    Query(p): Query<ROIDashboardParams>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .get_roi_dashboard(uid, org, p.from_date, p.to_date)
        .await
    {
        Ok(d) => Ok(Json(to_json_value(d)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn get_portfolio_summary(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(p): Query<PortfolioParams>,
) -> ApiResult<Json<serde_json::Value>> {
    // Only managers may view another owner's (or the whole organization's)
    // portfolio; everyone else is pinned to the units they own themselves.
    let owner_id = if require_manager(&user).is_ok() {
        p.owner_id
    } else {
        Some(user.user_id)
    };
    match s
        .owner_analytics_repo
        .get_portfolio_summary(OwnerPropertiesQuery {
            owner_id,
            organization_id: user.tenant_id,
        })
        .await
    {
        Ok(ps) => Ok(Json(to_json_value(ps)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn compare_properties(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(r): Json<PortfolioComparisonRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.compare_properties(org, r).await {
        Ok(c) => Ok(Json(to_json_value(c)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn list_auto_approval_rules(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .get_auto_approval_rules(user.user_id, org)
        .await
    {
        Ok(r) => Ok(Json(to_json_value(r)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn create_auto_approval_rule(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(r): Json<CreateRuleRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .create_auto_approval_rule(user.user_id, org, r.data)
        .await
    {
        Ok(rule) => Ok(Json(to_json_value(rule)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn update_auto_approval_rule(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(r): Json<UpdateAutoApprovalRule>,
) -> ApiResult<Json<serde_json::Value>> {
    match s
        .owner_analytics_repo
        .update_auto_approval_rule(id, user.user_id, r)
        .await
    {
        Ok(rule) => Ok(Json(to_json_value(rule)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn delete_auto_approval_rule(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    match s
        .owner_analytics_repo
        .delete_auto_approval_rule(id, user.user_id)
        .await
    {
        Ok(_) => Ok(StatusCode::NO_CONTENT),
        Err(e) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::not_found(&safe_error_message(&e))),
        )),
    }
}

async fn submit_expense(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Json(r): Json<SubmitExpenseRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .submit_expense_for_approval(user.user_id, org, r.data)
        .await
    {
        Ok(resp) => Ok(Json(to_json_value(resp)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

async fn list_expense_requests(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Query(q): Query<ExpenseRequestsQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s.owner_analytics_repo.list_expense_requests(org, q).await {
        Ok(r) => Ok(Json(to_json_value(r)?)),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(&safe_error_message(&e))),
        )),
    }
}

async fn review_expense(
    State(s): State<AppState>,
    TenantAuthUser(user): TenantAuthUser,
    Path(id): Path<Uuid>,
    Json(r): Json<ReviewExpenseRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    require_manager(&user)?;
    let org = user.tenant_id.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request("Tenant context required")),
        )
    })?;
    match s
        .owner_analytics_repo
        .review_expense(id, user.user_id, org, r)
        .await
    {
        Ok(e) => Ok(Json(to_json_value(e)?)),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&safe_error_message(&e))),
        )),
    }
}

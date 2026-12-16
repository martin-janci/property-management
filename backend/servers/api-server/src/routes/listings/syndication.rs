//! Listing syndication read routes — per-listing syndications/status plus the
//! Epic 105 organization syndication dashboard and stats (Story 105.3).

use super::shared::*;
use crate::state::AppState;
use api_core::extractors::ValidatedTenantExtractor;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use db::models::{
    ListingSyndication, OrganizationSyndicationStats, SyndicationDashboardQuery,
    SyndicationDashboardResponse, SyndicationStatusDashboard,
};
use uuid::Uuid;

/// Get syndications for a listing.
#[utoipa::path(
    get,
    path = "/api/v1/listings/{id}/syndications",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 200, description = "Listing syndications", body = Vec<ListingSyndication>),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_syndications(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ListingSyndication>>> {
    // Verify listing exists
    state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let syndications = state
        .listing_repo
        .get_syndications(id)
        .await
        .map_err(|e| db_error("get syndications", e))?;

    Ok(Json(syndications))
}

/// Get syndication status for a specific listing (Story 105.3).
#[utoipa::path(
    get,
    path = "/api/v1/listings/{id}/syndication/status",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 200, description = "Syndication status", body = SyndicationStatusDashboard),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_listing_syndication_status(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SyndicationStatusDashboard>> {
    let dashboard = state
        .listing_repo
        .get_syndication_status_dashboard(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("get syndication status", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    Ok(Json(dashboard))
}

/// Get syndication dashboard for organization (Story 105.3).
#[utoipa::path(
    get,
    path = "/api/v1/listings/syndication/dashboard",
    tag = "Listings",
    params(SyndicationDashboardQuery),
    responses(
        (status = 200, description = "Syndication dashboard", body = SyndicationDashboardResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_syndication_dashboard(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Query(query): Query<SyndicationDashboardQuery>,
) -> ApiResult<Json<SyndicationDashboardResponse>> {
    let (listings, total) = state
        .listing_repo
        .get_syndication_dashboard(tenant.tenant_id, &query)
        .await
        .map_err(|e| db_error("get syndication dashboard", e))?;

    let organization_stats = state
        .listing_repo
        .get_organization_syndication_stats(tenant.tenant_id)
        .await
        .map_err(|e| db_error("get organization stats", e))?;

    Ok(Json(SyndicationDashboardResponse {
        listings,
        total,
        // Echo the values the repository actually applied (same clamps).
        page: query.page.unwrap_or(1).max(1),
        limit: query.limit.unwrap_or(20).clamp(1, 100),
        organization_stats,
    }))
}

/// Get organization-wide syndication statistics (Story 105.3).
#[utoipa::path(
    get,
    path = "/api/v1/listings/syndication/stats",
    tag = "Listings",
    responses(
        (status = 200, description = "Organization syndication statistics", body = OrganizationSyndicationStats),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_organization_syndication_stats(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
) -> ApiResult<Json<OrganizationSyndicationStats>> {
    let stats = state
        .listing_repo
        .get_organization_syndication_stats(tenant.tenant_id)
        .await
        .map_err(|e| db_error("get syndication stats", e))?;

    Ok(Json(stats))
}

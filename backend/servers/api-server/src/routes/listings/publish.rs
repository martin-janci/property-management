//! Listing status + portal-publish routes (Story 15.3, 15.4; Epic 105:
//! Syndication Jobs & Status Propagation).

use super::shared::*;
use crate::services::SyndicationService;
use crate::state::AppState;
use api_core::extractors::ValidatedTenantExtractor;
use axum::{
    extract::{Path, State},
    Json,
};
use db::models::{
    listing_portal, listing_status, CreateSyndication, Listing, PublishListingResponse,
    SyndicationResult, UpdateListingStatus,
};
use uuid::Uuid;

/// Update listing status (Story 15.4, Epic 105: Status Propagation).
#[utoipa::path(
    put,
    path = "/api/v1/listings/{id}/status",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    request_body = UpdateListingStatus,
    responses(
        (status = 200, description = "Status updated", body = Listing),
        (status = 400, description = "Invalid status transition"),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn update_status(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateListingStatus>,
) -> ApiResult<Json<Listing>> {
    require_listing_editor(&tenant)?;
    // Validate status value
    let valid_statuses = [
        listing_status::DRAFT,
        listing_status::ACTIVE,
        listing_status::PAUSED,
        listing_status::SOLD,
        listing_status::RENTED,
        listing_status::ARCHIVED,
    ];

    if !valid_statuses.contains(&data.status.as_str()) {
        return Err(bad_request(format!("Invalid status: {}", data.status)));
    }

    // Get current listing to track previous status
    let existing = state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let previous_status = existing.status.clone();
    let new_status = data.status.clone();

    let listing = state
        .listing_repo
        .update_status(id, tenant.tenant_id, data)
        .await
        .map_err(|e| db_error("update status", e))?;

    // Epic 105, Story 105.2: Propagate status change to syndicated portals
    if previous_status != new_status {
        let syndication_service = SyndicationService::new(
            state.background_job_repo.clone(),
            state.listing_repo.clone(),
        );

        if let Err(e) = syndication_service
            .create_status_change_jobs(
                &listing,
                &previous_status,
                &new_status,
                Some(tenant.user_id),
            )
            .await
        {
            tracing::warn!(
                listing_id = %id,
                previous_status = %previous_status,
                new_status = %new_status,
                error = %e,
                "Failed to create status propagation jobs"
            );
            // Don't fail the status update if job creation fails
        }
    }

    Ok(Json(listing))
}

/// Publish listing to portals (Story 15.3, Epic 105: Syndication Jobs).
#[utoipa::path(
    post,
    path = "/api/v1/listings/{id}/publish",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    request_body = CreateSyndication,
    responses(
        (status = 200, description = "Listing published", body = PublishListingResponse),
        (status = 400, description = "Cannot publish listing"),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn publish_listing(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
    Json(data): Json<CreateSyndication>,
) -> ApiResult<Json<PublishListingResponse>> {
    require_listing_editor(&tenant)?;

    // Reject unknown portal names up front. Previously any string was written
    // as a `listing_syndications` row (and a background job queued for a portal
    // no worker handles), and a name over the column width failed in the DB
    // *after* the listing had already been flipped to `active`.
    const KNOWN_PORTALS: [&str; 4] = [
        listing_portal::REALITY_PORTAL,
        listing_portal::SREALITY,
        listing_portal::BEZREALITKY,
        listing_portal::NEHNUTELNOSTI,
    ];
    if let Some(unknown) = data
        .portals
        .iter()
        .find(|p| !KNOWN_PORTALS.contains(&p.as_str()))
    {
        return Err(bad_request(format!("Unknown portal: {unknown}")));
    }
    // Check listing exists and can be published
    let existing = state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    if !existing.can_publish() {
        return Err(bad_request(format!(
            "Cannot publish listing in '{}' status",
            existing.status
        )));
    }

    // Update status to active
    let listing = state
        .listing_repo
        .update_status(
            id,
            tenant.tenant_id,
            UpdateListingStatus {
                status: listing_status::ACTIVE.to_string(),
            },
        )
        .await
        .map_err(|e| db_error("update status", e))?;

    // Create syndications
    let syndications = state
        .listing_repo
        .create_syndications(id, data.clone())
        .await
        .map_err(|e| db_error("create syndications", e))?;

    // Build syndication results (initially all pending)
    let syndication_results: Vec<SyndicationResult> = syndications
        .iter()
        .map(|s| SyndicationResult {
            portal: s.portal.clone(),
            success: true,
            external_id: None,
            error: None,
        })
        .collect();

    // Epic 105, Story 105.1: Create async syndication jobs for each portal
    let syndication_service = SyndicationService::new(
        state.background_job_repo.clone(),
        state.listing_repo.clone(),
    );

    if let Err(e) = syndication_service
        .create_publish_jobs(&listing, &data.portals, Some(tenant.user_id))
        .await
    {
        tracing::warn!(
            listing_id = %id,
            portals = ?data.portals,
            error = %e,
            "Failed to create syndication publish jobs"
        );
        // Don't fail the publish if job creation fails - syndications are already created
    }

    Ok(Json(PublishListingResponse {
        listing_id: id,
        status: listing.status,
        syndication_results,
    }))
}

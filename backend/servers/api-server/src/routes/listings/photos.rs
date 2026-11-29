//! Listing photo management routes (Story 15.2) — list, add, reorder, delete.

use super::shared::*;
use crate::state::AppState;
use api_core::extractors::ValidatedTenantExtractor;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use db::models::{CreateListingPhoto, ListingPhoto, ReorderPhotos};
use uuid::Uuid;

/// Get photos for a listing.
#[utoipa::path(
    get,
    path = "/api/v1/listings/{id}/photos",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 200, description = "Listing photos", body = Vec<ListingPhoto>),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_photos(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ListingPhoto>>> {
    // Verify listing exists and belongs to org
    state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let photos = state
        .listing_repo
        .get_photos(id)
        .await
        .map_err(|e| db_error("get photos", e))?;

    Ok(Json(photos))
}

/// Add a photo to a listing.
#[utoipa::path(
    post,
    path = "/api/v1/listings/{id}/photos",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    request_body = CreateListingPhoto,
    responses(
        (status = 201, description = "Photo added", body = ListingPhoto),
        (status = 400, description = "Cannot add photos to listing"),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn add_photo(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
    Json(data): Json<CreateListingPhoto>,
) -> ApiResult<Json<ListingPhoto>> {
    require_listing_editor(&tenant)?;
    // Verify listing exists and can be edited
    let listing = state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    if !listing.can_edit() {
        return Err(bad_request(
            "Cannot add photos to listing in current status",
        ));
    }

    let photo = state
        .listing_repo
        .add_photo(id, data)
        .await
        .map_err(|e| db_error("add photo", e))?;

    Ok(Json(photo))
}

/// Reorder photos for a listing.
#[utoipa::path(
    post,
    path = "/api/v1/listings/{id}/photos/reorder",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    request_body = ReorderPhotos,
    responses(
        (status = 200, description = "Photos reordered"),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn reorder_photos(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
    Json(data): Json<ReorderPhotos>,
) -> ApiResult<StatusCode> {
    require_listing_editor(&tenant)?;
    // Verify listing exists
    state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    state
        .listing_repo
        .reorder_photos(id, data.photo_ids)
        .await
        .map_err(|e| db_error("reorder photos", e))?;

    Ok(axum::http::StatusCode::OK)
}

/// Delete a photo from a listing.
#[utoipa::path(
    delete,
    path = "/api/v1/listings/{id}/photos/{photo_id}",
    tag = "Listings",
    params(
        ("id" = Uuid, Path, description = "Listing ID"),
        ("photo_id" = Uuid, Path, description = "Photo ID")
    ),
    responses(
        (status = 204, description = "Photo deleted"),
        (status = 404, description = "Listing or photo not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn delete_photo(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path((id, photo_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    require_listing_editor(&tenant)?;
    // Verify listing exists
    state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let deleted = state
        .listing_repo
        .delete_photo(photo_id, id)
        .await
        .map_err(|e| db_error("delete photo", e))?;

    if !deleted {
        return Err(not_found("Photo not found"));
    }

    Ok(axum::http::StatusCode::NO_CONTENT)
}

//! Listing CRUD routes (Story 15.1, 15.4) — create, create-from-unit, list,
//! get, update, delete, plus org-wide statistics.

use super::shared::*;
use crate::state::AppState;
use api_core::extractors::{RlsConnection, ValidatedTenantExtractor};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use db::models::{
    listing_status, property_type as prop_type, CreateListing, CreateListingFromUnit, Listing,
    ListingListQuery, ListingPhoto, ListingStatistics, ListingSyndication, ListingWithDetails,
    UpdateListing,
};
use uuid::Uuid;

/// Create a new listing (Story 15.1).
#[utoipa::path(
    post,
    path = "/api/v1/listings",
    tag = "Listings",
    request_body = CreateListing,
    responses(
        (status = 201, description = "Listing created", body = Listing),
        (status = 400, description = "Invalid request"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn create_listing(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Json(data): Json<CreateListing>,
) -> ApiResult<Json<Listing>> {
    require_listing_editor(&tenant)?;
    let listing = state
        .listing_repo
        .create(data, tenant.tenant_id, tenant.user_id)
        .await
        .map_err(|e| db_error("create listing", e))?;

    Ok(Json(listing))
}

/// Create a listing from existing unit data (Story 15.1).
#[utoipa::path(
    post,
    path = "/api/v1/listings/from-unit",
    tag = "Listings",
    request_body = CreateListingFromUnit,
    responses(
        (status = 201, description = "Listing created from unit", body = Listing),
        (status = 400, description = "Invalid request"),
        (status = 404, description = "Unit not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn create_from_unit(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    mut rls: RlsConnection,
    Json(data): Json<CreateListingFromUnit>,
) -> ApiResult<Json<Listing>> {
    if let Err(e) = require_listing_editor(&tenant) {
        rls.release().await;
        return Err(e);
    }
    // Fetch unit data
    let unit = match state
        .unit_repo
        .find_by_id_rls(&mut **rls.conn(), data.unit_id)
        .await
    {
        Ok(Some(u)) => u,
        Ok(None) => {
            rls.release().await;
            return Err(not_found("Unit not found"));
        }
        Err(e) => {
            rls.release().await;
            return Err(db_error("fetch unit", e));
        }
    };

    // Fetch building data for address
    let building = match state
        .building_repo
        .find_by_id_rls(&mut **rls.conn(), unit.building_id)
        .await
    {
        // SECURITY (audit4): `find_by_id_rls` filters on id only and the
        // tables' RLS is not FORCEd, so a foreign org's unit/building would be
        // copied into this org's listing. Collapse it to 404.
        Ok(Some(b)) if b.organization_id == tenant.tenant_id => b,
        Ok(_) => {
            rls.release().await;
            return Err(not_found("Unit not found"));
        }
        Err(e) => {
            rls.release().await;
            return Err(db_error("fetch building", e));
        }
    };

    // Map unit_type to property_type
    let property_type = match unit.unit_type.as_str() {
        "apartment" => prop_type::APARTMENT,
        "commercial" => prop_type::COMMERCIAL,
        "parking" => prop_type::PARKING,
        "storage" => prop_type::STORAGE,
        _ => prop_type::OTHER,
    };

    // Generate title from unit data if not provided
    let title = data.title.unwrap_or_else(|| {
        let tx_type = if data.transaction_type == "sale" {
            "For Sale"
        } else {
            "For Rent"
        };
        format!(
            "{} {} - {} {}",
            unit.unit_type_display(),
            tx_type,
            building.street,
            building.city
        )
    });

    // Create listing with pre-populated data
    let create_data = CreateListing {
        unit_id: Some(data.unit_id),
        transaction_type: data.transaction_type,
        title,
        description: data.description,
        property_type: property_type.to_string(),
        size_sqm: unit.size_sqm,
        rooms: data.rooms.or(unit.rooms),
        bathrooms: data.bathrooms,
        floor: Some(unit.floor),
        total_floors: Some(building.total_floors),
        street: building.street,
        city: building.city,
        postal_code: building.postal_code,
        country: building.country,
        latitude: None,
        longitude: None,
        price: data.price,
        currency: data.currency,
        is_negotiable: data.is_negotiable,
        features: data.features,
    };

    let listing = match state
        .listing_repo
        .create(create_data, tenant.tenant_id, tenant.user_id)
        .await
    {
        Ok(l) => l,
        Err(e) => {
            rls.release().await;
            return Err(db_error("create listing", e));
        }
    };

    rls.release().await;
    Ok(Json(listing))
}

/// Default page size for listing queries when the client omits `limit`.
const DEFAULT_LISTINGS_LIMIT: i32 = 20;

/// Maximum page size a client may request from the listings endpoint.
///
/// SECURITY (code-review finding): the listings endpoint previously echoed an
/// unbounded `limit` straight through — a client could ask for an arbitrarily
/// large page, a DoS / resource-exhaustion vector. We clamp the page size at
/// the HTTP boundary, matching the `.min(100)` pagination cap used across the
/// repositories (bookings/audit/announcements/documents/… all cap at 100).
const MAX_LISTINGS_LIMIT: i32 = 100;

/// Normalize the client-supplied `limit` into a safe page size.
///
/// Defaults to [`DEFAULT_LISTINGS_LIMIT`] when absent and clamps into
/// `1..=MAX_LISTINGS_LIMIT` so neither an oversized page (DoS) nor a
/// zero/negative page size (bad OFFSET math) can reach the database.
fn clamp_listing_limit(limit: Option<i32>) -> i32 {
    limit
        .unwrap_or(DEFAULT_LISTINGS_LIMIT)
        .clamp(1, MAX_LISTINGS_LIMIT)
}

/// List listings for the organization.
#[utoipa::path(
    get,
    path = "/api/v1/listings",
    tag = "Listings",
    params(ListingListQuery),
    responses(
        (status = 200, description = "Listings list", body = ListingsResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_listings(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Query(query): Query<ListingListQuery>,
) -> ApiResult<Json<ListingsResponse>> {
    // Clamp the page size at the HTTP boundary (defense-in-depth + truthful
    // pagination metadata). The repository also caps the fetch, but clamping
    // here also guards against negative limits and keeps the reported `limit`
    // consistent with what was actually fetched.
    let effective_limit = clamp_listing_limit(query.limit);
    let query = ListingListQuery {
        limit: Some(effective_limit),
        ..query
    };

    let listings = state
        .listing_repo
        .list(tenant.tenant_id, &query)
        .await
        .map_err(|e| db_error("list listings", e))?;

    let total = state
        .listing_repo
        .count(tenant.tenant_id, &query)
        .await
        .map_err(|e| db_error("count listings", e))?;

    Ok(Json(ListingsResponse {
        listings,
        total,
        page: query.page.unwrap_or(1),
        limit: effective_limit,
    }))
}

/// Map a listing-photo fetch result into a handler response.
///
/// `get_listing` previously called `.unwrap_or_default()` on the photo
/// fetch, which silently dropped every photo whenever the fetch failed
/// (for example a row that fails to deserialize into `ListingPhoto`). That
/// made a transient/serialization error look like a listing with no photos.
/// Routing the result through this helper keeps the behavior in one place so
/// the edge case is surfaced instead of swallowed.
fn photos_or_error<E: std::fmt::Display>(
    result: Result<Vec<ListingPhoto>, E>,
) -> ApiResult<Vec<ListingPhoto>> {
    result.map_err(|e| db_error("fetch listing photos", e))
}

/// Surface a syndication-fetch failure instead of swallowing it.
///
/// `get_listing` previously called `.unwrap_or_default()` on the syndication
/// fetch, which silently dropped every syndication whenever the fetch failed
/// (a connection drop, a row that fails to deserialize into
/// `ListingSyndication`, etc.). That made a transient/DB error look like a
/// listing with no syndications. Routing the result through this helper — the
/// twin of `photos_or_error` — propagates the error as a 500 so the edge case
/// is surfaced instead of masked.
fn syndications_or_error<E: std::fmt::Display>(
    result: Result<Vec<ListingSyndication>, E>,
) -> ApiResult<Vec<ListingSyndication>> {
    result.map_err(|e| db_error("fetch listing syndications", e))
}

/// Get listing by ID.
#[utoipa::path(
    get,
    path = "/api/v1/listings/{id}",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 200, description = "Listing details", body = ListingWithDetails),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_listing(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ListingWithDetails>> {
    let listing = state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let photos = photos_or_error(state.listing_repo.get_photos(id).await)?;
    let syndications = syndications_or_error(state.listing_repo.get_syndications(id).await)?;

    Ok(Json(ListingWithDetails {
        listing,
        photos,
        syndications,
    }))
}

/// Update a listing.
#[utoipa::path(
    put,
    path = "/api/v1/listings/{id}",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    request_body = UpdateListing,
    responses(
        (status = 200, description = "Listing updated", body = Listing),
        (status = 400, description = "Cannot update listing in current status"),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn update_listing(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateListing>,
) -> ApiResult<Json<Listing>> {
    require_listing_editor(&tenant)?;
    // Check listing exists and can be edited
    let existing = state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    if !existing.can_edit() {
        return Err(bad_request(format!(
            "Cannot edit listing in '{}' status",
            existing.status
        )));
    }

    let listing = state
        .listing_repo
        .update(id, tenant.tenant_id, data)
        .await
        .map_err(|e| db_error("update listing", e))?;

    Ok(Json(listing))
}

/// Delete a listing.
#[utoipa::path(
    delete,
    path = "/api/v1/listings/{id}",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 204, description = "Listing deleted"),
        (status = 400, description = "Cannot delete active listing"),
        (status = 404, description = "Listing not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn delete_listing(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_listing_editor(&tenant)?;
    // Check listing exists
    let existing = state
        .listing_repo
        .find_by_id_and_org(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    // Only allow deleting draft listings
    if existing.status != listing_status::DRAFT {
        return Err(bad_request(
            "Cannot delete non-draft listing. Archive it instead.",
        ));
    }

    state
        .listing_repo
        .delete(id, tenant.tenant_id)
        .await
        .map_err(|e| db_error("delete listing", e))?;

    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Get statistics for organization's listings.
#[utoipa::path(
    get,
    path = "/api/v1/listings/statistics",
    tag = "Listings",
    responses(
        (status = 200, description = "Listing statistics", body = ListingStatistics),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_statistics(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
) -> ApiResult<Json<ListingStatistics>> {
    let stats = state
        .listing_repo
        .get_statistics(tenant.tenant_id)
        .await
        .map_err(|e| db_error("get statistics", e))?;

    Ok(Json(stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_or_error_surfaces_fetch_failure() {
        // Regression (code-review finding): get_listing must NOT silently
        // drop photos when the photo fetch fails (e.g. a row that fails to
        // deserialize into ListingPhoto). The failure must surface as a 500
        // rather than be reported as a listing with an empty photo list.
        let failed: Result<Vec<ListingPhoto>, String> =
            Err("photo row failed to deserialize".to_string());
        let mapped = photos_or_error(failed);
        assert!(
            mapped.is_err(),
            "a photo-fetch failure must surface as an error, not be swallowed into an empty list"
        );
        assert_eq!(
            mapped.unwrap_err().0,
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "a photo-fetch failure must map to 500 INTERNAL_SERVER_ERROR"
        );
    }

    #[test]
    fn photos_or_error_passes_photos_through() {
        let ok: Result<Vec<ListingPhoto>, String> = Ok(Vec::new());
        assert!(
            photos_or_error(ok).is_ok(),
            "a successful fetch must pass the photos through unchanged"
        );
    }

    #[test]
    fn syndications_or_error_surfaces_fetch_failure() {
        // Regression (code-review finding): get_listing must NOT silently drop
        // syndications when the syndication fetch fails. The handler previously
        // called `.unwrap_or_default()` on `get_syndications`, which turned any
        // real DB error (connection drop, row deserialization failure, etc.)
        // into an empty syndication list — making a broken listing look like one
        // that simply has no syndications. The failure must surface as a 500
        // instead of being swallowed, mirroring the `photos_or_error` fix on the
        // sibling photo fetch.
        let failed: Result<Vec<ListingSyndication>, String> =
            Err("syndication row failed to deserialize".to_string());
        let mapped = syndications_or_error(failed);
        assert!(
            mapped.is_err(),
            "a syndication-fetch failure must surface as an error, not be swallowed into an empty list"
        );
        assert_eq!(
            mapped.unwrap_err().0,
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "a syndication-fetch failure must map to 500 INTERNAL_SERVER_ERROR"
        );
    }

    #[test]
    fn syndications_or_error_passes_syndications_through() {
        let ok: Result<Vec<ListingSyndication>, String> = Ok(Vec::new());
        assert!(
            syndications_or_error(ok).is_ok(),
            "a successful fetch must pass the syndications through unchanged"
        );
    }

    #[test]
    fn clamp_listing_limit_caps_oversized_requests() {
        // Regression (code-review finding): the listings endpoint must NOT
        // honour an arbitrarily large `limit` — that is a DoS / resource
        // exhaustion vector. An oversized request must be clamped down to the
        // pagination cap used across the codebase (100).
        assert_eq!(
            clamp_listing_limit(Some(1_000_000)),
            MAX_LISTINGS_LIMIT,
            "an oversized limit must be clamped to MAX_LISTINGS_LIMIT"
        );
        assert_eq!(
            clamp_listing_limit(Some(i32::MAX)),
            MAX_LISTINGS_LIMIT,
            "i32::MAX must be clamped to MAX_LISTINGS_LIMIT, not echoed back"
        );
    }

    #[test]
    fn clamp_listing_limit_defaults_and_floors() {
        // Absent limit falls back to the default page size.
        assert_eq!(clamp_listing_limit(None), DEFAULT_LISTINGS_LIMIT);
        // A reasonable in-range request is passed through untouched.
        assert_eq!(clamp_listing_limit(Some(50)), 50);
        // Zero / negative limits (bad OFFSET math) are floored to at least 1.
        assert_eq!(
            clamp_listing_limit(Some(0)),
            1,
            "a zero limit must be floored to 1"
        );
        assert_eq!(
            clamp_listing_limit(Some(-5)),
            1,
            "a negative limit must be floored to 1"
        );
    }
}

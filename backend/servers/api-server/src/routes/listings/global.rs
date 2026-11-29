//! Phase 4: Global Portal Publish State (`is_published`).
//!
//! These two endpoints flip the `is_published` flag that opens the 4th RLS
//! context (PlatformHost / global-read across all orgs — see migrations 00135
//! and 00136). They are deliberately separate from `/{id}/publish` (which
//! queues external-portal syndication jobs — Epic 105).
//!
//! Auth (closes #851, #809): these handlers use the same validated tenant
//! extractor every other listings handler uses (consistent org/role extraction
//! from the membership-validated context), and gate the global-publish action
//! behind manager role — publishing a listing to the cross-org global portal is
//! a management action, not something any org member (e.g. a resident) may do.
//! The repository UPDATE remains org-scoped (UPDATE WHERE
//! organization_id = $caller_org) as a second defensive layer against
//! cross-tenant writes.

use super::shared::*;
use crate::state::AppState;
use api_core::extractors::ValidatedTenantExtractor;
use axum::{
    extract::{Path, State},
    Json,
};
use common::TenantRole;
use db::models::{AuditAction, CreateAuditLog, Listing};
use serde_json::json;
use uuid::Uuid;

/// Mark a listing as published to the global reality portal.
///
/// Sets `is_published = TRUE` and `published_at = NOW()`. The listing then
/// appears in queries served by the platform-host (PlatformHost) connection
/// context, alongside published listings from every other agency.
#[utoipa::path(
    post,
    path = "/api/v1/listings/{id}/global-publish",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 200, description = "Listing published to global portal", body = Listing),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Manager role required, or listing belongs to another organization"),
        (status = 404, description = "Listing not found")
    )
)]
pub async fn global_publish(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Listing>> {
    // Authz (closes #809): publishing to the cross-org global portal is a
    // manager action. `has_role` is hierarchical, so OrgAdmin / PlatformAdmin /
    // SuperAdmin (all above Manager) also pass.
    if !tenant.has_role(TenantRole::Manager) {
        return Err(forbidden(
            "Manager role required to publish listings to the global portal",
        ));
    }
    let org_id = tenant.tenant_id;

    let previous = state
        .listing_repo
        .find_by_id_and_org(id, org_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let listing = state
        .listing_repo
        .set_published(id, org_id)
        .await
        .map_err(|e| db_error("publish listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    // Audit. Best-effort: a logging failure must not surface a 500 on the
    // happy path (the publish itself succeeded). We log but don't propagate.
    let audit_result = state
        .audit_log_repo
        .create(CreateAuditLog {
            user_id: Some(tenant.user_id),
            action: AuditAction::ResourceUpdated,
            resource_type: Some("listing".to_string()),
            resource_id: Some(id),
            org_id: Some(org_id),
            details: Some(json!({
                "operation": "global_publish",
                "phase": "phase-4",
            })),
            old_values: Some(json!({
                "is_published": previous.is_published,
                "published_at": previous.published_at,
            })),
            new_values: Some(json!({
                "is_published": listing.is_published,
                "published_at": listing.published_at,
            })),
            ip_address: None,
            user_agent: None,
        })
        .await;
    if let Err(e) = audit_result {
        tracing::warn!(
            error = %e,
            listing_id = %id,
            org_id = %org_id,
            "Failed to write audit log for global_publish"
        );
    }

    Ok(Json(listing))
}

/// Withdraw a listing from the global reality portal.
///
/// Sets `is_published = FALSE` and clears `published_at`. The listing row
/// itself is preserved on the agency's own subdomain (invariant I-D — a
/// listing exists once; un-publishing only flips the global-read OR-clause
/// off).
#[utoipa::path(
    post,
    path = "/api/v1/listings/{id}/global-unpublish",
    tag = "Listings",
    params(("id" = Uuid, Path, description = "Listing ID")),
    responses(
        (status = 200, description = "Listing withdrawn from global portal", body = Listing),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Manager role required, or listing belongs to another organization"),
        (status = 404, description = "Listing not found")
    )
)]
pub async fn global_unpublish(
    State(state): State<AppState>,
    ValidatedTenantExtractor(tenant): ValidatedTenantExtractor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Listing>> {
    // Authz (closes #809): withdrawing from the global portal is the inverse
    // management action and is gated identically to `global_publish`.
    if !tenant.has_role(TenantRole::Manager) {
        return Err(forbidden(
            "Manager role required to withdraw listings from the global portal",
        ));
    }
    let org_id = tenant.tenant_id;

    let previous = state
        .listing_repo
        .find_by_id_and_org(id, org_id)
        .await
        .map_err(|e| db_error("fetch listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let listing = state
        .listing_repo
        .set_unpublished(id, org_id)
        .await
        .map_err(|e| db_error("unpublish listing", e))?
        .ok_or_else(|| not_found("Listing not found"))?;

    let audit_result = state
        .audit_log_repo
        .create(CreateAuditLog {
            user_id: Some(tenant.user_id),
            action: AuditAction::ResourceUpdated,
            resource_type: Some("listing".to_string()),
            resource_id: Some(id),
            org_id: Some(org_id),
            details: Some(json!({
                "operation": "global_unpublish",
                "phase": "phase-4",
            })),
            old_values: Some(json!({
                "is_published": previous.is_published,
                "published_at": previous.published_at,
            })),
            new_values: Some(json!({
                "is_published": listing.is_published,
                "published_at": listing.published_at,
            })),
            ip_address: None,
            user_agent: None,
        })
        .await;
    if let Err(e) = audit_result {
        tracing::warn!(
            error = %e,
            listing_id = %id,
            org_id = %org_id,
            "Failed to write audit log for global_unpublish"
        );
    }

    Ok(Json(listing))
}

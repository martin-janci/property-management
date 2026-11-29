//! Listing routes (UC-31, Epic 15) — Real estate listing management.
//! Extended for Epic 105: Portal Syndication, and Phase 4: Global Portal.
//!
//! Split by surface so each concern lives in its own module (this file was
//! previously a single 1.3k-line route file and a recurring review-fix churn
//! hotspot — see the pm-scrum-master split task, 2026-11-29):
//!
//! | Surface      | Module        | Handlers |
//! |--------------|---------------|----------|
//! | shared       | `shared`      | `ApiResult`, structured-error helpers, `require_listing_editor`, DTOs |
//! | crud         | `crud`        | create, create-from-unit, list, get, update, delete, statistics |
//! | photos       | `photos`      | get, add, reorder, delete (Story 15.2) |
//! | publish      | `publish`     | status update + portal publish (Story 15.3/15.4, Epic 105) |
//! | syndication  | `syndication` | per-listing syndications/status + org dashboard/stats (Epic 105) |
//! | global       | `global`      | global-publish / global-unpublish (Phase 4, `is_published`) |
//!
//! Public DTO types are re-exported here so `routes::listings::*` references
//! continue to resolve unchanged after the split.

mod crud;
mod global;
mod photos;
mod publish;
pub mod shared;
mod syndication;

use crate::state::AppState;
use axum::{
    routing::{delete, get, post, put},
    Router,
};

// Re-export public DTO types so external references via
// `routes::listings::<Type>` keep working after the split.
pub use shared::{ListingsResponse, UnitListingData};

/// Create listings router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", post(crud::create_listing))
        .route("/", get(crud::list_listings))
        .route("/from-unit", post(crud::create_from_unit))
        .route("/statistics", get(crud::get_statistics))
        // Epic 105: Syndication dashboard routes
        .route(
            "/syndication/dashboard",
            get(syndication::get_syndication_dashboard),
        )
        .route(
            "/syndication/stats",
            get(syndication::get_organization_syndication_stats),
        )
        .route("/{id}", get(crud::get_listing))
        .route("/{id}", put(crud::update_listing))
        .route("/{id}", delete(crud::delete_listing))
        .route("/{id}/status", put(publish::update_status))
        .route("/{id}/publish", post(publish::publish_listing))
        // Phase 4: Global Portal publish state (`is_published`).
        //
        // Distinct from `/{id}/publish` above (which creates external-portal
        // syndications and flips `status` to active — Epic 105 wiring). These
        // routes flip the platform-wide `is_published` flag that gates the
        // 4th RLS context (PlatformHost). Naming is `global-publish` /
        // `global-unpublish` to keep the difference unambiguous in logs and
        // SDKs. See ROADMAP.md Phase 4 and migrations 00135/00136.
        .route("/{id}/global-publish", post(global::global_publish))
        .route("/{id}/global-unpublish", post(global::global_unpublish))
        .route("/{id}/photos", get(photos::get_photos))
        .route("/{id}/photos", post(photos::add_photo))
        .route("/{id}/photos/reorder", post(photos::reorder_photos))
        .route("/{id}/photos/{photo_id}", delete(photos::delete_photo))
        .route("/{id}/syndications", get(syndication::get_syndications))
        // Epic 105: Per-listing syndication status
        .route(
            "/{id}/syndication/status",
            get(syndication::get_listing_syndication_status),
        )
}

//! Shared types, error helpers, and the role gate for the listing route surfaces.
//!
//! These items are split out of the per-surface handler modules (`crud`,
//! `photos`, `publish`, `syndication`, `global`) so each surface can
//! `use super::shared::*` without duplicating the structured-error helpers,
//! the request/response DTOs, or the `require_listing_editor` authorization
//! gate.

use axum::{http::StatusCode, Json};
use common::errors::ErrorResponse;
use common::{TenantContext, TenantRole};
use db::models::ListingSummary;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Error half of every listings handler result.
///
/// API-CONTRACT (code-review finding "listings-rs-unstructured-error-body"):
/// the listing handlers previously returned a bare `(StatusCode, String)`,
/// which Axum serializes as a `text/plain` body. Every other api-server route
/// group returns the structured JSON [`ErrorResponse`] envelope (`code` +
/// `message`) that the OpenAPI spec and the generated TS / Kotlin clients
/// expect, so listings diverged from the house contract and clients could not
/// parse a stable error `code` off these endpoints. Returning
/// `(StatusCode, Json<ErrorResponse>)` — the same alias used by
/// `routes/automation.rs`, `routes/unit_residents.rs`, etc. — puts them back
/// on the documented `application/json` error contract.
pub(crate) type ApiResult<T> = Result<T, (StatusCode, Json<ErrorResponse>)>;

/// Map a data-layer error to a sanitized, structured client response.
///
/// SECURITY (code-review finding "listings raw DB error leak"): the listing
/// handlers previously returned `format!("Failed to …: {e}")` straight to the
/// caller in the 500 body. A raw `sqlx::Error` / repository-error `Display`
/// leaks table and column names, SQL fragments, constraint names, and
/// sometimes pool / connection detail — none of which an API client should
/// ever see. Route every DB failure through this helper at the `map_err`
/// boundary instead: it writes the full error to the tracing log (where ops
/// can still find it) and returns an opaque, structured
/// `500 { code: "DATABASE_ERROR", message: "Internal server error" }` to the
/// client. Mirrors the `db_error` helpers already used by the other
/// api-server routes (e.g. `automation`, `budgets`).
///
/// `context` is a short description of the failed operation (e.g.
/// `"create listing"`); it is logged but never returned to the client. The
/// `Display` bound (rather than `sqlx::Error`) keeps the helper usable for the
/// repository-wrapped error types the handlers surface.
pub(crate) fn db_error(
    context: &str,
    e: impl std::fmt::Display,
) -> (StatusCode, Json<ErrorResponse>) {
    tracing::error!(context, error = %e, "listings handler DB error");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse::new(
            "DATABASE_ERROR",
            "Internal server error",
        )),
    )
}

/// Build a structured `404 Not Found` envelope.
pub(crate) fn not_found(message: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorResponse::not_found(message)),
    )
}

/// Build a structured `400 Bad Request` envelope.
pub(crate) fn bad_request(message: impl Into<String>) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse::new("BAD_REQUEST", message)),
    )
}

/// Build a structured `403 Forbidden` envelope.
pub(crate) fn forbidden(message: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::FORBIDDEN,
        Json(ErrorResponse::forbidden(message)),
    )
}

/// Listing mutations require at least a real-estate-agent tier role in the
/// tenant (managers, owners, property managers, agents). Plain tenants /
/// residents / guests are read-only. The role is the membership-validated one
/// from [`ValidatedTenantExtractor`](api_core::extractors::ValidatedTenantExtractor),
/// never the JWT claim.
///
/// SECURITY (audit4): listings previously used the non-validating
/// `TenantExtractor` (no membership check, role always Guest) and had no role
/// gate on mutations.
pub(crate) fn require_listing_editor(tenant: &TenantContext) -> ApiResult<()> {
    if tenant.has_role(TenantRole::RealEstateAgent) {
        Ok(())
    } else {
        Err(forbidden("Insufficient role to modify listings"))
    }
}

/// Paginated listings response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ListingsResponse {
    pub listings: Vec<ListingSummary>,
    pub total: i64,
    pub page: i32,
    pub limit: i32,
}

/// Unit data for pre-populating listing.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UnitListingData {
    pub unit_id: Uuid,
    pub building_id: Uuid,
    pub designation: String,
    pub unit_type: String,
    pub size_sqm: Option<Decimal>,
    pub rooms: Option<i32>,
    pub floor: i32,
    pub street: String,
    pub city: String,
    pub postal_code: String,
    pub country: String,
    pub building_name: Option<String>,
    pub total_floors: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// Regression (code-review finding "listings raw DB error leak"): every
    /// listing handler funnels DB failures through [`db_error`]. It must return
    /// a generic body and never echo the raw sqlx / repository error (table or
    /// column names, SQL fragments, constraint or connection detail) back to
    /// the client. Guards against reintroducing the `format!("Failed to …: {e}")`
    /// leak the handlers previously shipped.
    #[test]
    fn db_error_does_not_leak_raw_db_detail() {
        // An error whose Display carries internals a client must never see.
        let secret = "listings.secret_column constraint \"fk_secret\": connection to 10.0.0.5:5432";
        let (status, Json(body)) = db_error("fetch listing", secret);

        assert_eq!(
            status,
            StatusCode::INTERNAL_SERVER_ERROR,
            "a DB failure must map to 500"
        );
        assert!(
            !body.message.contains("secret_column")
                && !body.message.contains("fk_secret")
                && !body.message.contains("10.0.0.5"),
            "sanitized DB error body leaked raw detail: {}",
            body.message
        );
        assert_eq!(
            body.message, "Internal server error",
            "the client must only ever see the generic message"
        );
        // API-CONTRACT (code-review finding "listings-rs-unstructured-error-body"):
        // the structured envelope must expose a stable, machine-parseable `code`
        // so clients can branch on it — the whole point of migrating off the raw
        // `(StatusCode, String)` text body.
        assert_eq!(
            body.code, "DATABASE_ERROR",
            "DB failures must carry a stable error code clients can match on"
        );
    }

    /// Regression (code-review finding "listings-rs-unstructured-error-body"):
    /// listings error responses must be the structured `application/json`
    /// [`ErrorResponse`] envelope, NOT a bare `text/plain` string body. Before
    /// the fix the handlers returned `(StatusCode, String)`, which Axum
    /// serializes as `text/plain; charset=utf-8` — so the generated TS / Kotlin
    /// clients (and the OpenAPI contract) could not parse a stable error `code`
    /// off these endpoints. This asserts the wire content-type so a regression
    /// back to a raw string body is caught. It is written against the public
    /// `IntoResponse` output so it holds regardless of the concrete error tuple
    /// shape.
    #[test]
    fn listings_errors_use_structured_json_envelope() {
        use axum::http::header::CONTENT_TYPE;
        use axum::response::IntoResponse;

        for resp in [
            db_error("fetch listing", "boom").into_response(),
            not_found("Listing not found").into_response(),
            bad_request("Invalid status: zzz").into_response(),
            forbidden("Insufficient role to modify listings").into_response(),
        ] {
            assert_eq!(
                resp.headers().get(CONTENT_TYPE),
                Some(&axum::http::HeaderValue::from_static("application/json")),
                "listings error bodies must be the application/json ErrorResponse \
                 envelope, not a text/plain string body"
            );
        }
    }

    /// Regression (split of routes/listings.rs, 2026-11-29): the mutation role
    /// gate must admit real-estate-agent tier and above, and reject read-only
    /// tiers (tenant / resident / guest). The gate is the only line standing
    /// between a plain resident and create/update/delete/publish on listings
    /// (audit4), so the split locks its behavior down with a direct test rather
    /// than leaving it covered only transitively through the handlers.
    #[test]
    fn require_listing_editor_admits_editors_and_rejects_readonly() {
        let ctx = |role| TenantContext::new(Uuid::new_v4(), Uuid::new_v4(), role);

        // Editor-tier roles (>= RealEstateAgent) may mutate listings.
        for role in [
            TenantRole::SuperAdmin,
            TenantRole::PlatformAdmin,
            TenantRole::OrgAdmin,
            TenantRole::Manager,
            TenantRole::TechnicalManager,
            TenantRole::Owner,
            TenantRole::OwnerDelegate,
            TenantRole::PropertyManager,
            TenantRole::RealEstateAgent,
        ] {
            assert!(
                require_listing_editor(&ctx(role)).is_ok(),
                "{role:?} is an editor-tier role and must pass the listing mutation gate"
            );
        }

        // Read-only tiers must be refused with a structured 403.
        for role in [TenantRole::Tenant, TenantRole::Resident, TenantRole::Guest] {
            let err = require_listing_editor(&ctx(role))
                .expect_err("read-only role must be denied listing mutations");
            assert_eq!(
                err.0,
                StatusCode::FORBIDDEN,
                "{role:?} must be rejected with 403 FORBIDDEN"
            );
        }
    }
}

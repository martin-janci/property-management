//! Request guards and pure validation helpers for the Lease Abstraction
//! routes (Epic 133).
//!
//! These were previously inlined (and heavily duplicated) in
//! `routes/lease_abstraction.rs`: the `Tenant context required` guard alone
//! appeared in every handler. Extracting them here keeps the route file focused
//! on wiring + repository calls, and makes each guard independently unit
//! testable. Behaviour is byte-for-byte identical to the inlined versions —
//! same status codes, same error messages.

use api_core::extractors::AuthUser;
use axum::{http::StatusCode, Json};
use common::errors::ErrorResponse;
use serde::Serialize;
use uuid::Uuid;

/// Result type shared by every lease-abstraction handler and guard.
pub(super) type ApiResult<T> = Result<T, (StatusCode, Json<ErrorResponse>)>;

/// MIME types accepted for lease-document uploads.
pub(super) const ALLOWED_MIME_TYPES: [&str; 4] =
    ["application/pdf", "image/png", "image/jpeg", "image/tiff"];

/// Require a manager-class role (read from the caller's `TenantAuthUser`
/// membership) for the mutations of this module.
pub(super) fn require_manager(user: &AuthUser) -> ApiResult<()> {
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

/// Resolve the caller's tenant (organization) id, or reject with `400` when no
/// tenant context is attached to the request.
pub(super) fn require_tenant(user: &AuthUser) -> ApiResult<Uuid> {
    user.tenant_id.ok_or((
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse::bad_request("Tenant context required")),
    ))
}

/// Validate that an uploaded document's MIME type is one we can process.
pub(super) fn validate_mime_type(mime_type: &str) -> ApiResult<()> {
    if ALLOWED_MIME_TYPES.contains(&mime_type) {
        Ok(())
    } else {
        Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::bad_request(&format!(
                "Unsupported file type: {mime_type}. Supported types: PDF, PNG, JPEG, TIFF"
            ))),
        ))
    }
}

/// Serialize a value to `serde_json::Value`, mapping failures to a 500 response.
pub(super) fn to_json_value<T: Serialize>(value: T) -> ApiResult<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| {
        tracing::error!(error = %e, context = "lease_abstraction", "response serialization failed");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::internal_error(
                "Failed to serialize response",
            )),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::TenantRole;

    fn user_with_role(role: Option<TenantRole>) -> AuthUser {
        AuthUser {
            user_id: Uuid::nil(),
            email: "u@example.com".to_string(),
            name: "U".to_string(),
            tenant_id: Some(Uuid::nil()),
            role,
        }
    }

    #[test]
    fn require_manager_allows_manager_class_roles() {
        for role in [
            TenantRole::SuperAdmin,
            TenantRole::PlatformAdmin,
            TenantRole::OrgAdmin,
            TenantRole::Manager,
            TenantRole::TechnicalManager,
        ] {
            assert!(require_manager(&user_with_role(Some(role))).is_ok());
        }
    }

    #[test]
    fn require_manager_rejects_non_managers_and_missing_role() {
        for role in [Some(TenantRole::Owner), Some(TenantRole::Tenant), None] {
            let err =
                require_manager(&user_with_role(role)).expect_err("non-manager must be rejected");
            assert_eq!(err.0, StatusCode::FORBIDDEN);
        }
    }

    #[test]
    fn require_tenant_returns_id_when_present() {
        let id = Uuid::from_u128(42);
        let mut user = user_with_role(Some(TenantRole::Manager));
        user.tenant_id = Some(id);
        assert_eq!(require_tenant(&user).unwrap(), id);
    }

    #[test]
    fn require_tenant_rejects_missing_context() {
        let mut user = user_with_role(Some(TenantRole::Manager));
        user.tenant_id = None;
        let err = require_tenant(&user).expect_err("missing tenant must be rejected");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn validate_mime_type_accepts_supported_types() {
        for mime in ALLOWED_MIME_TYPES {
            assert!(
                validate_mime_type(mime).is_ok(),
                "{mime} should be accepted"
            );
        }
    }

    #[test]
    fn validate_mime_type_rejects_unsupported_type() {
        let err = validate_mime_type("application/zip").expect_err("unknown mime must be rejected");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn to_json_value_serializes_ok() {
        let v = to_json_value(serde_json::json!({ "a": 1 })).unwrap();
        assert_eq!(v["a"], 1);
    }
}

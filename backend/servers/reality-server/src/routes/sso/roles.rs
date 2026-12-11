//! Role-mapping domain for Reality Portal SSO (Story 96.3).
//!
//! PM -> Reality Portal role mapping tables, the authoritative role-derivation
//! helpers used by the token-exchange flow, and the public
//! `/api/v1/sso/roles` endpoint that surfaces the mapping to clients. Extracted
//! verbatim from `sso/mod.rs` as part of the Track-1 decomposition; behaviour
//! is unchanged.

use axum::{extract::State, response::IntoResponse, Json};
use serde::Serialize;
use utoipa::ToSchema;

use crate::state::AppState;

/// PM role to Reality Portal role mapping.
/// Maps Property Management roles to Reality Portal access levels.
pub mod role_mapping {
    /// PM role constants.
    pub mod pm_roles {
        pub const OWNER: &str = "owner";
        pub const MANAGER: &str = "manager";
        pub const TECHNICAL_MANAGER: &str = "technical_manager";
        pub const TENANT: &str = "tenant";
        pub const RESIDENT: &str = "resident";
        pub const PROPERTY_MANAGER: &str = "property_manager";
        pub const REAL_ESTATE_AGENT: &str = "real_estate_agent";
    }

    /// Reality Portal access levels.
    pub mod portal_roles {
        pub const AGENT: &str = "agent"; // Can manage listings
        pub const PROPERTY_OWNER: &str = "property_owner"; // Can list own properties
        pub const VERIFIED_USER: &str = "verified_user"; // Verified identity
        pub const USER: &str = "user"; // Basic portal user
    }

    /// Map PM role to Reality Portal role.
    pub fn map_pm_role_to_portal(pm_role: &str) -> &'static str {
        match pm_role {
            "real_estate_agent" => portal_roles::AGENT,
            "property_manager" => portal_roles::AGENT,
            "manager" => portal_roles::PROPERTY_OWNER,
            "owner" => portal_roles::PROPERTY_OWNER,
            "technical_manager" => portal_roles::VERIFIED_USER,
            "tenant" | "resident" => portal_roles::USER,
            _ => portal_roles::USER,
        }
    }

    /// Check if a PM role grants listing management access.
    pub fn can_manage_listings(pm_role: &str) -> bool {
        matches!(
            pm_role,
            "real_estate_agent" | "property_manager" | "manager" | "owner"
        )
    }

    /// Get all permissions for a portal role.
    pub fn get_portal_permissions(portal_role: &str) -> Vec<&'static str> {
        match portal_role {
            portal_roles::AGENT => vec![
                "listings:create",
                "listings:update",
                "listings:delete",
                "inquiries:manage",
                "analytics:view",
            ],
            portal_roles::PROPERTY_OWNER => {
                vec!["listings:create", "listings:update", "inquiries:view"]
            }
            portal_roles::VERIFIED_USER => vec!["inquiries:create", "favorites:manage"],
            portal_roles::USER => vec!["favorites:manage"],
            _ => vec![],
        }
    }
}

/// Mapped roles response.
#[derive(Debug, Serialize, ToSchema)]
pub struct MappedRolesResponse {
    /// PM role to portal role mappings.
    pub role_mappings: Vec<RoleMapping>,
    /// All available portal roles.
    pub portal_roles: Vec<PortalRoleInfo>,
}

/// Individual role mapping.
#[derive(Debug, Serialize, ToSchema)]
pub struct RoleMapping {
    /// PM role name.
    pub pm_role: String,
    /// Mapped portal role.
    pub portal_role: String,
    /// Whether this role can manage listings.
    pub can_manage_listings: bool,
}

/// Portal role information.
#[derive(Debug, Serialize, ToSchema)]
pub struct PortalRoleInfo {
    /// Role identifier.
    pub role: String,
    /// Role description.
    pub description: String,
    /// Permissions granted.
    pub permissions: Vec<String>,
}

/// Get role mappings between PM and Reality Portal.
///
/// Returns the mapping configuration for PM roles to Reality Portal roles,
/// useful for UI display and permission checking.
#[utoipa::path(
    get,
    path = "/api/v1/sso/roles",
    tag = "SSO",
    responses(
        (status = 200, description = "Role mappings", body = MappedRolesResponse)
    )
)]
pub async fn get_mapped_roles(State(_state): State<AppState>) -> impl IntoResponse {
    let role_mappings = vec![
        RoleMapping {
            pm_role: role_mapping::pm_roles::REAL_ESTATE_AGENT.to_string(),
            portal_role: role_mapping::portal_roles::AGENT.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::PROPERTY_MANAGER.to_string(),
            portal_role: role_mapping::portal_roles::AGENT.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::MANAGER.to_string(),
            portal_role: role_mapping::portal_roles::PROPERTY_OWNER.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::OWNER.to_string(),
            portal_role: role_mapping::portal_roles::PROPERTY_OWNER.to_string(),
            can_manage_listings: true,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::TECHNICAL_MANAGER.to_string(),
            portal_role: role_mapping::portal_roles::VERIFIED_USER.to_string(),
            can_manage_listings: false,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::TENANT.to_string(),
            portal_role: role_mapping::portal_roles::USER.to_string(),
            can_manage_listings: false,
        },
        RoleMapping {
            pm_role: role_mapping::pm_roles::RESIDENT.to_string(),
            portal_role: role_mapping::portal_roles::USER.to_string(),
            can_manage_listings: false,
        },
    ];

    let portal_roles = vec![
        PortalRoleInfo {
            role: role_mapping::portal_roles::AGENT.to_string(),
            description: "Real estate agent with full listing management".to_string(),
            permissions: role_mapping::get_portal_permissions(role_mapping::portal_roles::AGENT)
                .iter()
                .map(|s| s.to_string())
                .collect(),
        },
        PortalRoleInfo {
            role: role_mapping::portal_roles::PROPERTY_OWNER.to_string(),
            description: "Property owner who can list own properties".to_string(),
            permissions: role_mapping::get_portal_permissions(
                role_mapping::portal_roles::PROPERTY_OWNER,
            )
            .iter()
            .map(|s| s.to_string())
            .collect(),
        },
        PortalRoleInfo {
            role: role_mapping::portal_roles::VERIFIED_USER.to_string(),
            description: "Verified user with enhanced access".to_string(),
            permissions: role_mapping::get_portal_permissions(
                role_mapping::portal_roles::VERIFIED_USER,
            )
            .iter()
            .map(|s| s.to_string())
            .collect(),
        },
        PortalRoleInfo {
            role: role_mapping::portal_roles::USER.to_string(),
            description: "Basic portal user".to_string(),
            permissions: role_mapping::get_portal_permissions(role_mapping::portal_roles::USER)
                .iter()
                .map(|s| s.to_string())
                .collect(),
        },
    ];

    Json(MappedRolesResponse {
        role_mappings,
        portal_roles,
    })
}

/// Extract roles from OAuth scope string.
fn extract_roles_from_scope(scope: Option<&str>) -> Option<Vec<String>> {
    scope.map(|s| {
        s.split_whitespace()
            .filter(|part| part.starts_with("role:"))
            .map(|part| part.strip_prefix("role:").unwrap_or(part).to_string())
            .collect()
    })
}

/// Derive the caller's authoritative PM roles for portal-role mapping.
///
/// Security (#2249 — portal privilege escalation): roles are derived **only**
/// from the introspected PM token's OAuth `scope`. Client-supplied `requested`
/// roles (`ExchangeTokenRequest.roles`) may only ever *narrow* (intersect) that
/// authoritative set — they can never expand it, nor act as a fallback source
/// when the scope carries no roles.
///
/// Previously the handler used
/// `extract_roles_from_scope(scope).or_else(|| requested)`, which turned the
/// client-supplied filter into a role *source*: a holder of any active but
/// role-less PM token could self-assign an elevated portal role simply by
/// sending `roles: ["agent"]`. The intersection below closes that hole while
/// preserving the intended "client may filter down to a subset" behaviour.
pub(crate) fn derive_pm_roles(scope: Option<&str>, requested: Option<&[String]>) -> Vec<String> {
    let scope_roles = extract_roles_from_scope(scope).unwrap_or_default();
    match requested {
        // Narrowing filter: keep only authoritative roles the client also asked
        // for. An empty or non-overlapping filter yields an empty set (→ lowest
        // privilege), never an expansion.
        Some(filter) => scope_roles
            .into_iter()
            .filter(|r| filter.iter().any(|f| f == r))
            .collect(),
        // No filter supplied: use the authoritative scope roles as-is.
        None => scope_roles,
    }
}

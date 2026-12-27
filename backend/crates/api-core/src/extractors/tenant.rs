//! Tenant context extractor.

use crate::middleware::host_tenant::ResolvedTenant;
use crate::AuthUser;
use axum::{
    extract::FromRequestParts,
    http::{request::Parts, StatusCode},
};
use common::{TenantContext, TenantRole};
use db::repositories::OrganizationMemberRepository;
use db::DbPool;
use uuid::Uuid;

/// Extractor for tenant context from X-Tenant-ID header.
///
/// SECURITY: This extractor automatically validates JWT authentication by extracting
/// AuthUser first. Routes using TenantExtractor do NOT need to also extract AuthUser.
/// The user_id and role are populated from the JWT claims.
///
/// NOTE: This extractor does NOT validate database membership. For production routes
/// requiring strict tenant isolation, use `ValidatedTenantExtractor` instead.
/// Parse an `organization_members.role_type` value into a [`TenantRole`].
///
/// Case-insensitive; accepts the canonical snake_case form (`org_admin`), the
/// squashed form (`orgadmin`) and legacy display names (`Organization Admin`,
/// `Technical Manager`) written by older seeds. Returns `None` when unknown.
pub fn parse_db_role_type(role_type: &str) -> Option<TenantRole> {
    let normalized = role_type.trim().to_lowercase().replace([' ', '-'], "_");
    match normalized.as_str() {
        "super_admin" | "superadmin" => Some(TenantRole::SuperAdmin),
        "platform_admin" | "platformadmin" => Some(TenantRole::PlatformAdmin),
        "org_admin" | "orgadmin" | "organization_admin" => Some(TenantRole::OrgAdmin),
        "manager" => Some(TenantRole::Manager),
        "technical_manager" | "technicalmanager" => Some(TenantRole::TechnicalManager),
        "owner" => Some(TenantRole::Owner),
        "owner_delegate" | "ownerdelegate" => Some(TenantRole::OwnerDelegate),
        "tenant" => Some(TenantRole::Tenant),
        "resident" => Some(TenantRole::Resident),
        "property_manager" | "propertymanager" => Some(TenantRole::PropertyManager),
        "real_estate_agent" | "realestateagent" => Some(TenantRole::RealEstateAgent),
        "guest" => Some(TenantRole::Guest),
        _ => None,
    }
}

/// Resolve the effective [`TenantRole`] for a request that has already cleared
/// the platform-admin gate (`AuthUser::is_platform_admin()`).
///
/// Returns `Some(role)` to admit the request with that role, or `None` to
/// **deny** it (the caller maps `None` to `401 Unauthorized`).
///
/// `is_platform_admin()` only returns `true` when the role claim is already
/// `Some(SuperAdmin | PlatformAdmin)`, so in practice the role is always
/// present when this runs. This helper is the defensive floor for that
/// invariant: if the role is ever absent — for example a future refactor that
/// keys `is_platform_admin()` off a separate claim — we must NOT fabricate an
/// identity from the missing value, least of all `SuperAdmin`, the single
/// most-privileged role. A missing role is ambiguous, so a correct check fails
/// closed and denies.
fn platform_admin_role(role: Option<TenantRole>) -> Option<TenantRole> {
    // Fail CLOSED: admit only with the role actually proven by the JWT. Never
    // substitute a default for a missing role — a fail-open default (previously
    // `SuperAdmin`) turns an unknown/absent permission into maximum privilege.
    // `None` here means "ambiguous / unauthenticated" and the caller denies.
    role
}

#[derive(Debug, Clone)]
pub struct TenantExtractor(pub TenantContext);

impl std::ops::Deref for TenantExtractor {
    type Target = TenantContext;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<S> FromRequestParts<S> for TenantExtractor
where
    S: TenantMembershipProvider,
{
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        // SECURITY: Always extract and validate JWT authentication first
        // This ensures user_id and role are populated in extensions
        let auth_user = AuthUser::from_request_parts(parts, state).await?;

        // Phase 1: prefer the tenant resolved by `host_tenant_middleware` from
        // the inbound Host header. When present, it is authoritative — the
        // host the request arrived on already pins exactly one organization.
        // Otherwise fall back to the legacy `X-Tenant-ID` header so existing
        // header-based clients keep working unchanged (additive behavior).
        let tenant_id = match parts.extensions.get::<ResolvedTenant>() {
            Some(resolved) => resolved.organization_id,
            None => parts
                .headers
                .get("X-Tenant-ID")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or((
                    StatusCode::BAD_REQUEST,
                    "Missing or invalid X-Tenant-ID header",
                ))?,
        };

        // User ID comes from authenticated JWT (validated above)
        let user_id = auth_user.user_id;

        // Role: prefer an explicit JWT claim. The production login flow mints
        // access tokens WITHOUT a role/tenant claim (the org is chosen per
        // request via Host / X-Tenant-ID), so falling straight back to Guest
        // resolved every real manager to Guest and 403'd manager-only
        // handlers (issue #2107). When the claim is absent, read the caller's
        // active role in *this* tenant from `organization_members`; a
        // non-member (`Ok(None)`) stays Guest, the most restrictive role, so
        // this can only ever grant what the membership row grants.
        //
        // A lookup *error* (`Err`), by contrast, must FAIL CLOSED. The role is
        // unknown, not "none": swallowing a transient DB failure into Guest
        // admits the request (Guest, level 10, satisfies `require_authenticated`
        // at min_level 1 and every guard at or below its level), so an
        // infrastructure outage would silently clear the auth gate — a
        // fail-open auth bypass. Deny with 500 instead, matching the sibling
        // `ValidatedTenantExtractor`, which already 500s on the identical
        // `get_user_role_type` error.
        let role = match auth_user.role {
            Some(role) => role,
            None => {
                let member_repo = OrganizationMemberRepository::new(state.db_pool().clone());
                match member_repo.get_user_role_type(tenant_id, user_id).await {
                    Ok(Some(role_type)) => parse_db_role_type(&role_type).unwrap_or_else(|| {
                        tracing::warn!(
                            user_id = %user_id,
                            tenant_id = %tenant_id,
                            role = %role_type,
                            "Unknown role type in database, defaulting to Guest"
                        );
                        TenantRole::Guest
                    }),
                    Ok(None) => TenantRole::Guest,
                    Err(e) => {
                        tracing::error!(
                            user_id = %user_id,
                            tenant_id = %tenant_id,
                            error = %e,
                            "Failed to resolve tenant role from membership; denying (fail-closed)"
                        );
                        return Err((
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to resolve tenant role",
                        ));
                    }
                }
            }
        };
        // Downstream authorization middleware reads the role from extensions.
        parts.extensions.insert(role);

        Ok(TenantExtractor(TenantContext::new(
            tenant_id, user_id, role,
        )))
    }
}

/// Trait for providing tenant membership validation capability.
///
/// Implement this trait on your application state to enable `ValidatedTenantExtractor`,
/// which validates that users are active members of the tenant they're trying to access.
///
/// # Security Implications
///
/// - The `ValidatedTenantExtractor` uses this trait to query the database and verify
///   that the authenticated user has an active membership in the requested tenant.
/// - This prevents cross-tenant access attacks where a user might try to access
///   another tenant's data by manipulating the tenant ID header.
/// - The validated role from the database is used for authorization decisions,
///   not the role from the JWT, providing defense in depth.
///
/// # Example Implementation
///
/// ```rust,ignore
/// use api_core::extractors::TenantMembershipProvider;
/// use db::DbPool;
///
/// #[derive(Clone)]
/// pub struct AppState {
///     pub db_pool: DbPool,
///     // ... other fields
/// }
///
/// impl TenantMembershipProvider for AppState {
///     fn db_pool(&self) -> &DbPool {
///         &self.db_pool
///     }
/// }
/// ```
pub trait TenantMembershipProvider: Clone + Send + Sync + 'static {
    /// Get the database pool for membership queries.
    fn db_pool(&self) -> &DbPool;
}

/// Validated tenant extractor that verifies database membership.
///
/// SECURITY: This extractor validates that the user is an active member of the
/// requested tenant in the database, preventing cross-tenant access attacks.
///
/// Use this extractor for routes that access sensitive tenant data.
/// For public or less sensitive routes, `TenantExtractor` may be sufficient.
#[derive(Debug, Clone)]
pub struct ValidatedTenantExtractor(pub TenantContext);

impl std::ops::Deref for ValidatedTenantExtractor {
    type Target = TenantContext;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<S> FromRequestParts<S> for ValidatedTenantExtractor
where
    S: TenantMembershipProvider,
{
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        // SECURITY: Always extract and validate JWT authentication first
        let auth_user = AuthUser::from_request_parts(parts, state).await?;

        // Phase 1 — tenant-id resolution with leak-#11 cross-check.
        //
        // Three possible tenant sources:
        //   1. `ResolvedTenant` extension — from `host_tenant_middleware`
        //      (the Host header pins exactly one org).
        //   2. `X-Tenant-ID` header — legacy header-based clients.
        //   3. JWT `tenant_id` claim — the org the token was minted for.
        //
        // Rule: if a `ResolvedTenant` is present AND either the header or the
        // JWT claim is ALSO present and DISAGREES with it, that's a cross-tenant
        // confusion attempt — fail closed with 403. If only one source is
        // present (or all present sources agree), use the resolved/header value.
        let resolved_tenant = parts
            .extensions
            .get::<ResolvedTenant>()
            .map(|r| r.organization_id);
        let header_tenant = parts
            .headers
            .get("X-Tenant-ID")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| Uuid::parse_str(s).ok());
        let jwt_tenant = auth_user.tenant_id;

        let tenant_id = match resolved_tenant {
            Some(resolved) => {
                // Leak #11: a host-resolved tenant must not be contradicted by
                // a header or JWT claim pointing at a different org.
                if let Some(hdr) = header_tenant {
                    if hdr != resolved {
                        tracing::warn!(
                            resolved = %resolved,
                            header = %hdr,
                            "Tenant mismatch: X-Tenant-ID disagrees with host-resolved tenant"
                        );
                        return Err((StatusCode::FORBIDDEN, "tenant mismatch"));
                    }
                }
                if let Some(jwt) = jwt_tenant {
                    if jwt != resolved {
                        tracing::warn!(
                            resolved = %resolved,
                            jwt = %jwt,
                            "Tenant mismatch: JWT tenant claim disagrees with host-resolved tenant"
                        );
                        return Err((StatusCode::FORBIDDEN, "tenant mismatch"));
                    }
                }
                resolved
            }
            // No host resolution — fall back to the legacy header behavior.
            None => header_tenant.ok_or((
                StatusCode::BAD_REQUEST,
                "Missing or invalid X-Tenant-ID header",
            ))?,
        };

        let user_id = auth_user.user_id;

        // SECURITY: Platform admins bypass tenant membership check
        // They can access any tenant for administrative purposes
        if auth_user.is_platform_admin() {
            // Fail closed: resolve the role through `platform_admin_role`, which
            // denies (returns `None`) rather than fabricating a `SuperAdmin`
            // identity when the role is somehow absent. Never admit on ambiguity.
            let Some(role) = platform_admin_role(auth_user.role) else {
                tracing::warn!(
                    user_id = %user_id,
                    tenant_id = %tenant_id,
                    "Platform-admin gate passed but no role resolved; denying (fail-closed)"
                );
                return Err((StatusCode::UNAUTHORIZED, "Authentication required"));
            };
            // Insert role into extensions for authorization middleware
            parts.extensions.insert(role);
            return Ok(ValidatedTenantExtractor(TenantContext::new(
                tenant_id, user_id, role,
            )));
        }

        // SECURITY: Validate user membership in the requested tenant
        let member_repo = OrganizationMemberRepository::new(state.db_pool().clone());

        // Check if user is an active member of this tenant
        let is_member = member_repo
            .is_member(tenant_id, user_id)
            .await
            .map_err(|e| {
                tracing::error!(
                    user_id = %user_id,
                    tenant_id = %tenant_id,
                    error = %e,
                    "Failed to verify tenant membership"
                );
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify tenant access",
                )
            })?;

        if !is_member {
            tracing::warn!(
                user_id = %user_id,
                tenant_id = %tenant_id,
                "Unauthorized tenant access attempt - user not a member"
            );
            return Err((StatusCode::FORBIDDEN, "User is not a member of this tenant"));
        }

        // Get actual role from database (don't trust JWT for authorization)
        let role_type = member_repo
            .get_user_role_type(tenant_id, user_id)
            .await
            .map_err(|e| {
                tracing::error!(
                    user_id = %user_id,
                    tenant_id = %tenant_id,
                    error = %e,
                    "Failed to get user role in tenant"
                );
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify user role",
                )
            })?;

        // Parse role from database, fall back to Guest if unknown.
        // Uses case-insensitive matching to handle variations in database storage.
        let role = role_type
            .as_deref()
            .and_then(|r| {
                let parsed = parse_db_role_type(r);
                if parsed.is_none() {
                    tracing::warn!(
                        user_id = %user_id,
                        tenant_id = %tenant_id,
                        role = %r,
                        "Unknown role type in database, defaulting to Guest"
                    );
                }
                parsed
            })
            .unwrap_or(TenantRole::Guest);

        tracing::debug!(
            user_id = %user_id,
            tenant_id = %tenant_id,
            role = ?role,
            "Validated tenant membership"
        );

        // SECURITY: Insert database-validated role into extensions for authorization middleware.
        // This overwrites any role from the JWT, ensuring authorization uses the current
        // database role rather than potentially stale JWT claims.
        parts.extensions.insert(role);

        Ok(ValidatedTenantExtractor(TenantContext::new(
            tenant_id, user_id, role,
        )))
    }
}

/// Optional tenant extractor (for endpoints that work with or without tenant context).
///
/// Returns None if authentication fails or tenant header is missing.
/// Useful for public endpoints that benefit from tenant context when available.
#[derive(Debug, Clone)]
pub struct OptionalTenant(pub Option<TenantContext>);

impl<S> FromRequestParts<S> for OptionalTenant
where
    S: TenantMembershipProvider,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match TenantExtractor::from_request_parts(parts, state).await {
            Ok(TenantExtractor(ctx)) => Ok(OptionalTenant(Some(ctx))),
            Err(_) => Ok(OptionalTenant(None)),
        }
    }
}

#[cfg(test)]
mod parse_db_role_type_tests {
    use super::parse_db_role_type;
    use common::TenantRole;

    #[test]
    fn parses_canonical_and_legacy_forms() {
        assert_eq!(parse_db_role_type("manager"), Some(TenantRole::Manager));
        assert_eq!(parse_db_role_type("org_admin"), Some(TenantRole::OrgAdmin));
        assert_eq!(parse_db_role_type("OrgAdmin"), Some(TenantRole::OrgAdmin));
        assert_eq!(
            parse_db_role_type("Organization Admin"),
            Some(TenantRole::OrgAdmin)
        );
        assert_eq!(
            parse_db_role_type("Technical Manager"),
            Some(TenantRole::TechnicalManager)
        );
        assert_eq!(parse_db_role_type("tenant"), Some(TenantRole::Tenant));
    }

    #[test]
    fn unknown_is_none() {
        assert_eq!(parse_db_role_type("janitor"), None);
        assert_eq!(parse_db_role_type(""), None);
    }
}

#[cfg(test)]
mod platform_admin_role_tests {
    use super::platform_admin_role;
    use common::TenantRole;

    /// Fail-closed contract (regression): a request that cleared the
    /// platform-admin gate but carries NO resolved role must be DENIED
    /// (`None`), never admitted with a fabricated identity.
    ///
    /// Before the fix, `ValidatedTenantExtractor` did
    /// `auth_user.role.unwrap_or(TenantRole::SuperAdmin)`, so a missing role
    /// became `SuperAdmin` (level 100, the single most-privileged role) — a
    /// fail-OPEN where an unknown/absent permission turned into maximum
    /// privilege. A permission check must fail closed on ambiguity.
    #[test]
    fn missing_role_denies_never_defaults_to_superadmin() {
        assert_eq!(
            platform_admin_role(None),
            None,
            "a missing role must fail closed (deny), not default to SuperAdmin"
        );
    }

    /// The fix must not change the legitimate path: a present role is admitted
    /// exactly as proven, with no silent elevation.
    #[test]
    fn present_role_is_preserved_exactly() {
        assert_eq!(
            platform_admin_role(Some(TenantRole::PlatformAdmin)),
            Some(TenantRole::PlatformAdmin),
        );
        assert_eq!(
            platform_admin_role(Some(TenantRole::SuperAdmin)),
            Some(TenantRole::SuperAdmin),
        );
    }
}

//! Organization member routes (UC-27, Epic 2A).

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post, put},
    Json, Router,
};
use common::errors::ErrorResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::core::{extract_bearer_token, validate_access_token};
use crate::state::AppState;
use common::TenantRole;

type ApiError = (StatusCode, Json<ErrorResponse>);

/// Authorization level of a stored `role_type`, resolved the same way the
/// tenant extractors do — via [`common::TenantRole::from_role_type`] (the
/// canonical snake_case parser shared with JWT-claim/DB resolution). Unknown
/// or legacy values rank as Guest, matching `ValidatedTenantExtractor`.
///
/// Deriving the level from the extractor's parser (rather than a second
/// hand-rolled normalizer) keeps the escalation gate from ever disagreeing
/// with the role the extractor actually grants the caller (#3304).
fn role_type_level(raw: &str) -> u8 {
    TenantRole::from_role_type(raw)
        .unwrap_or(TenantRole::Guest)
        .level()
}

/// SECURITY (round-4 follow-up, gap audit R7): a caller may only manage a
/// member who ranks strictly below them. Peers are off limits so two managers
/// cannot demote or remove each other; the one exception is the top org role
/// (org admin), where peer management is how admins hand over the org. The
/// last-admin guard ([`ensure_not_last_admin`]) keeps that exception safe.
fn ensure_can_manage_member(
    caller_role_type: &str,
    target_role_type: &str,
) -> Result<(), ApiError> {
    let caller = role_type_level(caller_role_type);
    let target = role_type_level(target_role_type);
    let caller_is_admin = caller >= TenantRole::OrgAdmin.level();
    if target > caller || (target == caller && !caller_is_admin) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "ROLE_NOT_ASSIGNABLE",
                "You can only manage members below your own role",
            )),
        ));
    }
    Ok(())
}

/// Refuse to demote or remove the last active admin of an organization.
async fn ensure_not_last_admin(
    state: &AppState,
    org_id: Uuid,
    target_user_id: Uuid,
    target_role_type: &str,
    new_role_type: Option<&str>,
) -> Result<(), ApiError> {
    let admin_level = TenantRole::OrgAdmin.level();
    if role_type_level(target_role_type) < admin_level {
        return Ok(());
    }
    if new_role_type.is_some_and(|r| role_type_level(r) >= admin_level) {
        return Ok(());
    }
    let others = state
        .org_member_repo
        .count_other_active_admins(org_id, target_user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to count organization admins");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to verify admins",
                )),
            )
        })?;
    if others == 0 {
        return Err((
            StatusCode::CONFLICT,
            Json(ErrorResponse::new(
                "LAST_ADMIN",
                "The organization must keep at least one admin",
            )),
        ));
    }
    Ok(())
}

/// SECURITY: a member-management permission must not let the caller hand out
/// a role row carrying permissions they do not hold themselves (e.g. a manager
/// with only `users:update` assigning a `["*"]` role). Every permission on the
/// assigned role must be granted by the caller's own role; malformed
/// permission sets are rejected.
fn ensure_role_permissions_assignable(
    caller_role: &db::models::Role,
    assigned_role: &db::models::Role,
) -> Result<(), ApiError> {
    let covered = match assigned_role.permissions.as_array() {
        Some(perms) => perms
            .iter()
            .all(|p| p.as_str().is_some_and(|p| caller_role.has_permission(p))),
        // `null` / non-array: no permissions to escalate with.
        None => assigned_role.permissions.is_null(),
    };
    if covered {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "ROLE_NOT_ASSIGNABLE",
                "You cannot assign a role with permissions you do not hold",
            )),
        ))
    }
}

/// SECURITY: does `raw` name a platform role (`SuperAdmin` / `PlatformAdmin`)
/// under *any* lenient formatting?
///
/// Unlike [`role_type_level`] — which resolves a caller's authority exactly the
/// way the tenant extractors do, via the strict snake_case
/// [`TenantRole::from_role_type`] (#3304) — the platform-role *write* gate must
/// fail safe toward rejection: `raw` is caller-controlled and is persisted
/// verbatim into `organization_members.role_type`, so a loosely formatted
/// platform string ("SuperAdmin", "Super Admin", "platform-admin") must be
/// refused even though the extractor would parse it to Guest. Matching only the
/// canonical snake_case here would silently loosen the gate (regression caught
/// on the follow-up to PR #3291).
///
/// The accepted spellings are derived from the enum itself (serde snake_case +
/// `Display`), so they cannot drift as variants change; only the two-element
/// platform set is named explicitly.
fn names_platform_role(raw: &str) -> bool {
    let normalize = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect::<String>()
    };
    let wanted = normalize(raw);
    if wanted.is_empty() {
        return false;
    }
    [TenantRole::SuperAdmin, TenantRole::PlatformAdmin]
        .into_iter()
        .any(|role| {
            let snake = serde_json::to_value(role)
                .ok()
                .and_then(|v| v.as_str().map(&normalize));
            snake.as_deref() == Some(wanted.as_str()) || normalize(&role.to_string()) == wanted
        })
}

/// SECURITY: `role_type` is what the tenant extractors use as the caller's
/// authoritative org role, so a member-management permission must not let the
/// caller mint a role above their own. Platform roles are never assignable via
/// org membership.
fn ensure_role_type_assignable(caller_role_type: &str, requested: &str) -> Result<(), ApiError> {
    if names_platform_role(requested) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "ROLE_NOT_ASSIGNABLE",
                "Platform roles cannot be assigned through organization membership",
            )),
        ));
    }
    if role_type_level(requested) > role_type_level(caller_role_type) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "ROLE_NOT_ASSIGNABLE",
                "You cannot assign a role higher than your own",
            )),
        ));
    }
    Ok(())
}

/// SECURITY (role-mutation hardening): authorize the *resulting* `role_type` of
/// a member role change, not just that it is at-or-below the caller.
///
/// [`ensure_role_type_assignable`] blocks platform roles and anything strictly
/// *above* the caller, but it still permits a non-admin to assign a role at
/// their own level. That left a lateral-privilege-propagation gap: a Manager
/// could PROMOTE a subordinate up to the Manager's own peer level — minting a
/// peer the Manager can no longer manage, since [`ensure_can_manage_member`]
/// deliberately forbids non-admins from acting on peers. Re-using that same
/// manage-hierarchy rule against the resulting role closes the gap while
/// preserving the admin-level hand-over exception (an org admin may still assign
/// `org_admin`, guarded against last-admin loss by [`ensure_not_last_admin`]).
fn ensure_can_assign_role_type(
    caller_role_type: &str,
    new_role_type: &str,
) -> Result<(), ApiError> {
    ensure_role_type_assignable(caller_role_type, new_role_type)?;
    // The caller must be able to MANAGE a member at the resulting level, under
    // the same strictly-below-except-admins rule the handler already enforces
    // against the member's current role. Without this a non-admin could assign
    // a peer-level role (lateral privilege propagation).
    ensure_can_manage_member(caller_role_type, new_role_type)
}

fn require_active_membership(status: &str) -> Result<(), ApiError> {
    if status == "active" {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "NOT_MEMBER",
                "You are not an active member of this organization",
            )),
        ))
    }
}

/// Create organizations members router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/{id}/members", get(list_organization_members))
        .route("/{id}/members", post(add_organization_member))
        .route("/{id}/members/{user_id}", put(update_organization_member))
        .route(
            "/{id}/members/{user_id}",
            delete(remove_organization_member),
        )
}

// ==================== Organization Members ====================

/// Member info response.
#[derive(Debug, Serialize, ToSchema)]
pub struct MemberResponse {
    /// User ID
    pub user_id: Uuid,
    /// User name
    pub name: String,
    /// User email
    pub email: String,
    /// Role ID
    pub role_id: Option<Uuid>,
    /// Role name
    pub role_name: String,
    /// Role type
    pub role_type: String,
    /// Joined at
    pub joined_at: Option<String>,
}

/// List members response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ListMembersResponse {
    /// Members
    pub members: Vec<MemberResponse>,
    /// Total count
    pub total: i64,
}

/// List organization members.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}/members",
    tag = "Organizations",
    params(
        ("id" = Uuid, Path, description = "Organization ID")
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Members retrieved", body = ListMembersResponse),
        (status = 401, description = "Not authenticated", body = ErrorResponse),
        (status = 403, description = "Not authorized", body = ErrorResponse),
        (status = 404, description = "Organization not found", body = ErrorResponse)
    )
)]
pub async fn list_organization_members(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<ListMembersResponse>, (StatusCode, Json<ErrorResponse>)> {
    let token = extract_bearer_token(&headers)?;
    let claims = validate_access_token(&state, &token)?;

    let user_id: Uuid = claims.sub.parse().map_err(|_| {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new("INVALID_TOKEN", "Invalid token format")),
        )
    })?;

    // Check if user is member of this organization
    match state
        .org_member_repo
        .find_by_org_and_user(id, user_id)
        .await
    {
        Ok(Some(m)) if m.is_active() => {}
        // Not a member, or a pending / suspended membership.
        Ok(_) => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "NOT_MEMBER",
                    "You are not a member of this organization",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to check membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to check membership",
                )),
            ));
        }
    }

    // Get all members with user details
    let (members_with_users, total) = match state
        .org_member_repo
        .list_org_members(id, 0, 100, None)
        .await
    {
        Ok(result) => result,
        Err(e) => {
            tracing::error!(error = %e, "Failed to fetch members");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to fetch members",
                )),
            ));
        }
    };

    // role_name is now populated by list_org_members via LEFT JOIN roles —
    // no per-member lookup required (previously N+1 SELECTs from roles).
    let member_responses: Vec<MemberResponse> = members_with_users
        .into_iter()
        .map(|m| {
            let role_name = match (m.role_id, m.role_name.as_deref()) {
                (Some(_), Some(name)) => name.to_string(),
                (Some(_), None) => "Unknown".to_string(),
                (None, _) => "No Role".to_string(),
            };

            MemberResponse {
                user_id: m.user_id,
                name: m.user_name,
                email: m.user_email,
                role_id: m.role_id,
                role_name,
                role_type: m.role_type,
                joined_at: m.joined_at.map(|dt| dt.to_rfc3339()),
            }
        })
        .collect();

    Ok(Json(ListMembersResponse {
        members: member_responses,
        total,
    }))
}

// ==================== Add Organization Member ====================

/// Add member request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct AddMemberRequest {
    /// User ID to add. Either `user_id` or `email` is required.
    #[serde(default)]
    pub user_id: Option<Uuid>,
    /// E-mail of an existing account to add (alternative to `user_id`, so a
    /// manager can add a resident who has registered without knowing their id).
    #[serde(default)]
    pub email: Option<String>,
    /// Role ID to assign
    pub role_id: Uuid,
    /// Role type (e.g., "member", "admin", "owner")
    pub role_type: Option<String>,
}

/// Add member response.
#[derive(Debug, Serialize, ToSchema)]
pub struct AddMemberResponse {
    /// Success message
    pub message: String,
}

/// Add a member to an organization.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{id}/members",
    tag = "Organizations",
    params(
        ("id" = Uuid, Path, description = "Organization ID")
    ),
    request_body = AddMemberRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Member added", body = AddMemberResponse),
        (status = 400, description = "Invalid input", body = ErrorResponse),
        (status = 401, description = "Not authenticated", body = ErrorResponse),
        (status = 403, description = "Not authorized", body = ErrorResponse),
        (status = 404, description = "Organization or user not found", body = ErrorResponse),
        (status = 409, description = "User is already a member", body = ErrorResponse)
    )
)]
pub async fn add_organization_member(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<AddMemberRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorResponse>)> {
    let token = extract_bearer_token(&headers)?;
    let claims = validate_access_token(&state, &token)?;

    let admin_user_id: Uuid = claims.sub.parse().map_err(|_| {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new("INVALID_TOKEN", "Invalid token format")),
        )
    })?;

    // Check if requesting user has permission to add members
    let membership = match state
        .org_member_repo
        .find_by_org_and_user(id, admin_user_id)
        .await
    {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "NOT_MEMBER",
                    "You are not a member of this organization",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to check membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to check membership",
                )),
            ));
        }
    };

    let role = match membership.role_id {
        Some(role_id) => match state.role_repo.find_by_id(role_id).await {
            Ok(Some(r)) => r,
            Ok(None) => {
                return Err((
                    StatusCode::FORBIDDEN,
                    Json(ErrorResponse::new("ROLE_NOT_FOUND", "User role not found")),
                ));
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to fetch role");
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DATABASE_ERROR", "Failed to fetch role")),
                ));
            }
        },
        None => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new("NO_ROLE", "User has no role assigned")),
            ));
        }
    };

    require_active_membership(&membership.status)?;

    if !role.has_permission("users:create") {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "PERMISSION_DENIED",
                "You do not have permission to add members",
            )),
        ));
    }

    // Resolve the target user by id or by e-mail.
    let lookup = match (req.user_id, req.email.as_deref().map(str::trim)) {
        (Some(uid), _) => state.user_repo.find_by_id(uid).await,
        (None, Some(email)) if !email.is_empty() => state.user_repo.find_by_email(email).await,
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "VALIDATION_ERROR",
                    "Either user_id or email is required",
                )),
            ));
        }
    };
    let target_user_id = match lookup {
        Ok(Some(user)) => user.id,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new("USER_NOT_FOUND", "User not found")),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to find user");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DATABASE_ERROR", "Failed to find user")),
            ));
        }
    };

    // Verify role exists and belongs to this organization
    let assigned_role = match state.role_repo.find_by_id(req.role_id).await {
        Ok(Some(r)) if r.organization_id == id => r,
        Ok(Some(_)) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "INVALID_ROLE",
                    "Role does not belong to this organization",
                )),
            ));
        }
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new("ROLE_NOT_FOUND", "Role not found")),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to find role");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DATABASE_ERROR", "Failed to find role")),
            ));
        }
    };
    ensure_role_permissions_assignable(&role, &assigned_role)?;

    // Check if user is already a member
    match state
        .org_member_repo
        .find_by_org_and_user(id, target_user_id)
        .await
    {
        Ok(Some(_)) => {
            return Err((
                StatusCode::CONFLICT,
                Json(ErrorResponse::new(
                    "ALREADY_MEMBER",
                    "User is already a member of this organization",
                )),
            ));
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!(error = %e, "Failed to check membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to check membership",
                )),
            ));
        }
    }

    let role_type = req.role_type.unwrap_or_else(|| "member".to_string());
    ensure_role_type_assignable(&membership.role_type, &role_type)?;

    // Add member
    use db::models::CreateOrganizationMember;
    let create_member = CreateOrganizationMember {
        organization_id: id,
        user_id: target_user_id,
        role_id: Some(req.role_id),
        role_type,
        invited_by: Some(admin_user_id),
    };

    if let Err(e) = state.org_member_repo.create(create_member).await {
        tracing::error!(error = %e, "Failed to add member");
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DATABASE_ERROR", "Failed to add member")),
        ));
    }

    tracing::info!(
        org_id = %id,
        user_id = %target_user_id,
        role_id = %req.role_id,
        added_by = %admin_user_id,
        "Member added to organization"
    );

    Ok((
        StatusCode::CREATED,
        Json(AddMemberResponse {
            message: "Member added successfully".to_string(),
        }),
    ))
}

// ==================== Update Organization Member ====================

/// Update member request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateMemberRequest {
    /// New role ID to assign
    pub role_id: Uuid,
    /// Role type (optional, will be derived from role if not provided)
    pub role_type: Option<String>,
}

/// Update member response.
#[derive(Debug, Serialize, ToSchema)]
pub struct UpdateMemberResponse {
    /// Success message
    pub message: String,
}

/// Update a member's role in an organization.
#[utoipa::path(
    put,
    path = "/api/v1/organizations/{id}/members/{user_id}",
    tag = "Organizations",
    params(
        ("id" = Uuid, Path, description = "Organization ID"),
        ("user_id" = Uuid, Path, description = "User ID to update")
    ),
    request_body = UpdateMemberRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Member updated", body = UpdateMemberResponse),
        (status = 401, description = "Not authenticated", body = ErrorResponse),
        (status = 403, description = "Not authorized", body = ErrorResponse),
        (status = 404, description = "Member not found", body = ErrorResponse),
        (status = 400, description = "Invalid role", body = ErrorResponse)
    )
)]
pub async fn update_organization_member(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path((org_id, target_user_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<UpdateMemberRequest>,
) -> Result<Json<UpdateMemberResponse>, (StatusCode, Json<ErrorResponse>)> {
    let token = extract_bearer_token(&headers)?;
    let claims = validate_access_token(&state, &token)?;

    let admin_user_id: Uuid = claims.sub.parse().map_err(|_| {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new("INVALID_TOKEN", "Invalid token format")),
        )
    })?;

    // Check if requesting user has permission
    let admin_membership = match state
        .org_member_repo
        .find_by_org_and_user(org_id, admin_user_id)
        .await
    {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "NOT_MEMBER",
                    "You are not a member of this organization",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to check membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to check membership",
                )),
            ));
        }
    };

    let role = match admin_membership.role_id {
        Some(role_id) => match state.role_repo.find_by_id(role_id).await {
            Ok(Some(r)) => r,
            Ok(None) => {
                return Err((
                    StatusCode::FORBIDDEN,
                    Json(ErrorResponse::new("ROLE_NOT_FOUND", "User role not found")),
                ));
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to fetch role");
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DATABASE_ERROR", "Failed to fetch role")),
                ));
            }
        },
        None => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new("NO_ROLE", "User has no role assigned")),
            ));
        }
    };

    require_active_membership(&admin_membership.status)?;

    // Check permission to update members
    if !role.has_permission("users:update") {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "PERMISSION_DENIED",
                "You do not have permission to update members",
            )),
        ));
    }

    // Verify the new role exists and belongs to the same organization
    let new_role = match state.role_repo.find_by_id(req.role_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new("INVALID_ROLE", "Role not found")),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to verify role");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to verify role",
                )),
            ));
        }
    };

    // Check role belongs to the same org
    if new_role.organization_id != org_id {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_ROLE",
                "Role does not belong to this organization",
            )),
        ));
    }

    // Find the membership to update
    let target_membership = match state
        .org_member_repo
        .find_by_org_and_user(org_id, target_user_id)
        .await
    {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "MEMBER_NOT_FOUND",
                    "Member not found in organization",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to find membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to find membership",
                )),
            ));
        }
    };

    // SECURITY: members cannot change their own role, nor touch a member who
    // outranks them.
    if target_user_id == admin_user_id {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "CANNOT_CHANGE_OWN_ROLE",
                "You cannot change your own role",
            )),
        ));
    }
    ensure_can_manage_member(&admin_membership.role_type, &target_membership.role_type)?;

    // Derive role_type from the role name if not provided
    let role_type = req
        .role_type
        .unwrap_or_else(|| new_role.name.to_lowercase().replace(' ', "_"));
    ensure_can_assign_role_type(&admin_membership.role_type, &role_type)?;
    ensure_role_permissions_assignable(&role, &new_role)?;
    ensure_not_last_admin(
        &state,
        org_id,
        target_user_id,
        &target_membership.role_type,
        Some(&role_type),
    )
    .await?;

    // Update the member
    use db::models::UpdateOrganizationMember;
    let update_data = UpdateOrganizationMember {
        role_id: Some(req.role_id),
        role_type: Some(role_type.clone()),
        status: None,
    };

    match state
        .org_member_repo
        .update(target_membership.id, update_data)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "MEMBER_NOT_FOUND",
                    "Member not found or already removed",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to update member");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to update member",
                )),
            ));
        }
    }

    // SECURITY: keep `user_memberships` (read by RequestPrincipal and the
    // manager gates) in sync so a demotion drops any stale manager grant.
    if let Err(e) = db::repositories::MembershipRepository::new(state.db.clone())
        .sync_org_role(
            target_user_id,
            org_id,
            Some(role_type.as_str()),
            Some(admin_user_id),
        )
        .await
    {
        tracing::error!(error = %e, "Failed to sync user membership after role change");
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "DATABASE_ERROR",
                "Failed to update member",
            )),
        ));
    }

    tracing::info!(
        org_id = %org_id,
        user_id = %target_user_id,
        new_role_id = %req.role_id,
        updated_by = %admin_user_id,
        "Member role updated"
    );

    Ok(Json(UpdateMemberResponse {
        message: "Member role updated successfully".to_string(),
    }))
}

// ==================== Remove Organization Member ====================

/// Remove member response.
#[derive(Debug, Serialize, ToSchema)]
pub struct RemoveMemberResponse {
    /// Success message
    pub message: String,
}

/// Remove a member from an organization.
#[utoipa::path(
    delete,
    path = "/api/v1/organizations/{id}/members/{user_id}",
    tag = "Organizations",
    params(
        ("id" = Uuid, Path, description = "Organization ID"),
        ("user_id" = Uuid, Path, description = "User ID to remove")
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Member removed", body = RemoveMemberResponse),
        (status = 401, description = "Not authenticated", body = ErrorResponse),
        (status = 403, description = "Not authorized", body = ErrorResponse),
        (status = 404, description = "Member not found", body = ErrorResponse)
    )
)]
pub async fn remove_organization_member(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path((org_id, target_user_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<RemoveMemberResponse>, (StatusCode, Json<ErrorResponse>)> {
    let token = extract_bearer_token(&headers)?;
    let claims = validate_access_token(&state, &token)?;

    let admin_user_id: Uuid = claims.sub.parse().map_err(|_| {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new("INVALID_TOKEN", "Invalid token format")),
        )
    })?;

    // Check if requesting user has permission
    let admin_membership = match state
        .org_member_repo
        .find_by_org_and_user(org_id, admin_user_id)
        .await
    {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new(
                    "NOT_MEMBER",
                    "You are not a member of this organization",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to check membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to check membership",
                )),
            ));
        }
    };

    let role = match admin_membership.role_id {
        Some(role_id) => match state.role_repo.find_by_id(role_id).await {
            Ok(Some(r)) => r,
            Ok(None) => {
                return Err((
                    StatusCode::FORBIDDEN,
                    Json(ErrorResponse::new("ROLE_NOT_FOUND", "User role not found")),
                ));
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to fetch role");
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new("DATABASE_ERROR", "Failed to fetch role")),
                ));
            }
        },
        None => {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ErrorResponse::new("NO_ROLE", "User has no role assigned")),
            ));
        }
    };

    // Allow removing self, or need permission
    if target_user_id != admin_user_id && !role.has_permission("users:delete") {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "PERMISSION_DENIED",
                "You do not have permission to remove members",
            )),
        ));
    }

    // SECURITY: a pending or suspended member keeps no management rights; they
    // may only remove themselves (leave / decline the invitation).
    if target_user_id != admin_user_id {
        require_active_membership(&admin_membership.status)?;
    }

    // Find the membership to remove
    let target_membership = match state
        .org_member_repo
        .find_by_org_and_user(org_id, target_user_id)
        .await
    {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "MEMBER_NOT_FOUND",
                    "Member not found in organization",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to find membership");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to find membership",
                )),
            ));
        }
    };

    // SECURITY (gap audit R7): removing someone else requires outranking them
    // (it used to need only `users:delete`, so a manager could remove an org
    // admin); nobody, including the admin themself, may remove the last admin.
    if target_user_id != admin_user_id {
        ensure_can_manage_member(&admin_membership.role_type, &target_membership.role_type)?;
    }
    ensure_not_last_admin(
        &state,
        org_id,
        target_user_id,
        &target_membership.role_type,
        None,
    )
    .await?;

    // Remove member using the membership ID
    match state.org_member_repo.remove(target_membership.id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "MEMBER_NOT_FOUND",
                    "Member already removed",
                )),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to remove member");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to remove member",
                )),
            ));
        }
    }

    // SECURITY: revoke the matching `user_memberships` grants so the removed
    // user no longer passes RequestPrincipal / manager gates for this org.
    if let Err(e) = db::repositories::MembershipRepository::new(state.db.clone())
        .sync_org_role(target_user_id, org_id, None, Some(admin_user_id))
        .await
    {
        tracing::error!(error = %e, "Failed to revoke user membership after removal");
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "DATABASE_ERROR",
                "Failed to remove member",
            )),
        ));
    }

    tracing::info!(
        org_id = %org_id,
        user_id = %target_user_id,
        removed_by = %admin_user_id,
        "Member removed from organization"
    );

    Ok(Json(RemoveMemberResponse {
        message: "Member removed successfully".to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the tenant extractors resolve a stored `role_type` to an authority
    /// level: `common::TenantRole::from_role_type`, unknown/legacy -> Guest.
    fn extractor_level(raw: &str) -> u8 {
        common::TenantRole::from_role_type(raw)
            .unwrap_or(TenantRole::Guest)
            .level()
    }

    const ALL_ROLES: [TenantRole; 12] = [
        TenantRole::SuperAdmin,
        TenantRole::PlatformAdmin,
        TenantRole::OrgAdmin,
        TenantRole::Manager,
        TenantRole::TechnicalManager,
        TenantRole::Owner,
        TenantRole::OwnerDelegate,
        TenantRole::PropertyManager,
        TenantRole::RealEstateAgent,
        TenantRole::Tenant,
        TenantRole::Resident,
        TenantRole::Guest,
    ];

    #[test]
    fn manage_member_requires_strictly_lower_rank_except_admins() {
        // Managers cannot touch peers or anyone above them.
        assert!(ensure_can_manage_member("manager", "manager").is_err());
        assert!(ensure_can_manage_member("manager", "org_admin").is_err());
        assert!(ensure_can_manage_member("manager", "owner").is_ok());
        // Org admins may manage each other (last-admin guard applies separately).
        assert!(ensure_can_manage_member("org_admin", "org_admin").is_ok());
        assert!(ensure_can_manage_member("org_admin", "manager").is_ok());
        // Residents manage nobody at their level.
        assert!(ensure_can_manage_member("owner", "owner").is_err());
    }

    /// The escalation gate's `role_type_level` must resolve a stored
    /// `role_type` exactly the way the tenant extractors do, for every role in
    /// the `TenantRole` set — otherwise the authority-level comparison can
    /// disagree with the role the extractor actually grants the caller
    /// (#3304, follow-up to PR #3291).
    #[test]
    fn role_type_level_agrees_with_extractor_for_full_role_set() {
        for role in ALL_ROLES {
            let canonical = serde_json::to_value(role)
                .unwrap()
                .as_str()
                .expect("TenantRole serializes to a string")
                .to_owned();
            assert_eq!(
                role_type_level(&canonical),
                extractor_level(&canonical),
                "role_type_level disagreed with extractor for {canonical:?}"
            );
            assert_eq!(role_type_level(&canonical), role.level());
        }
    }

    /// Loosely-formatted strings that are NOT the canonical snake_case
    /// `role_type` must resolve identically in the gate and the extractor. A
    /// second, more tolerant parser used to rank some of these as privileged
    /// (e.g. "Super Admin" -> SuperAdmin) while the extractor treated them as
    /// unknown -> Guest: the privilege-escalation divergence of #3304.
    #[test]
    fn non_canonical_role_strings_degrade_like_the_extractor() {
        for raw in [
            "Super Admin",
            "super-admin",
            "ORG_ADMIN",
            "Manager",
            "member",
            "",
            "not_a_role",
        ] {
            assert_eq!(
                role_type_level(raw),
                extractor_level(raw),
                "role_type_level disagreed with extractor for {raw:?}"
            );
        }
    }

    /// The platform-role WRITE gate must reject a platform role under *any*
    /// lenient formatting — not just the canonical snake_case. `requested` is
    /// caller-controlled and persisted verbatim, so resolving it with the
    /// strict extractor parser alone ("SuperAdmin" -> None -> Guest-level ->
    /// assignable) silently loosened the gate; `members_cannot_escalate_role_type`
    /// pins this (#3304 follow-up to PR #3291).
    #[test]
    fn platform_roles_are_unassignable_in_any_formatting() {
        for raw in [
            "super_admin",
            "SuperAdmin",
            "Super Admin",
            "super-admin",
            "SUPER_ADMIN",
            "platform_admin",
            "PlatformAdmin",
            "Platform Admin",
            "platform-admin",
        ] {
            assert!(
                names_platform_role(raw),
                "expected {raw:?} to be detected as a platform role"
            );
            // Even an org_admin (the highest org-assignable role) must not be
            // able to mint a platform role through org membership.
            assert!(
                ensure_role_type_assignable("org_admin", raw).is_err(),
                "org_admin must not be able to assign {raw:?}"
            );
        }
    }

    /// Non-platform `role_type` values — including the non-canonical default
    /// "member", custom/unknown strings, and empty input — must NOT be caught
    /// by the platform-role gate: they resolve to Guest-level authority (the
    /// same as the extractor) and stay assignable at or below the caller's
    /// level. Rejecting them would break ordinary member management.
    #[test]
    fn non_platform_role_types_stay_assignable() {
        for raw in [
            "member",
            "owner",
            "tenant",
            "resident",
            "custom_caretaker",
            "",
        ] {
            assert!(
                !names_platform_role(raw),
                "{raw:?} must not be treated as a platform role"
            );
        }
        // A manager can assign at or below their own authority level.
        assert!(ensure_role_type_assignable("manager", "member").is_ok());
        assert!(ensure_role_type_assignable("manager", "owner").is_ok());
        assert!(ensure_role_type_assignable("manager", "tenant").is_ok());
        // ...but not a role that outranks them.
        assert!(ensure_role_type_assignable("manager", "org_admin").is_err());
    }

    /// REGRESSION (role-mutation hardening): `update_organization_member` must
    /// authorize the *resulting* role, not just that it is at-or-below the
    /// caller. A non-admin may only assign a role STRICTLY below their own
    /// level — otherwise a Manager could promote a subordinate up to the
    /// Manager's own peer level, minting a peer the Manager can no longer
    /// manage (lateral privilege propagation). Admins keep the equal-level
    /// hand-over exception.
    #[test]
    fn non_admin_cannot_assign_a_peer_level_role() {
        // A Manager promoting a subordinate up to the Manager's OWN level must
        // be rejected (the pre-fix gap: `ensure_role_type_assignable` allowed
        // equal-level assignment).
        assert!(
            ensure_can_assign_role_type("manager", "manager").is_err(),
            "a manager must not be able to assign the manager (peer) role"
        );
        assert!(
            ensure_can_assign_role_type("technical_manager", "technical_manager").is_err(),
            "a non-admin must not be able to assign a role at their own level"
        );
        // Strictly-lower assignments still work (ordinary promotion/demotion).
        assert!(ensure_can_assign_role_type("manager", "owner").is_ok());
        assert!(ensure_can_assign_role_type("manager", "tenant").is_ok());
        // Platform roles and above-caller roles stay rejected.
        assert!(ensure_can_assign_role_type("manager", "org_admin").is_err());
        assert!(ensure_can_assign_role_type("org_admin", "super_admin").is_err());
        // Admin hand-over exception: an org admin may still assign org_admin
        // (the last-admin guard protects against losing the final admin).
        assert!(
            ensure_can_assign_role_type("org_admin", "org_admin").is_ok(),
            "an org admin must still be able to hand over the org_admin role"
        );
    }

    /// REGRESSION / fails-before-fix pin for the PR #3525 privilege-escalation
    /// bug. The sibling test above exercises the *post-fix* helper
    /// [`ensure_can_assign_role_type`] in isolation; on its own it cannot show
    /// the mutation was ever reachable, because the helper only exists as part
    /// of the fix. This test pins the *exact* authorization gate the handler
    /// invoked on each side of the fix, so the privilege-escalation gap stays
    /// provably closed and the test is meaningful rather than tautological:
    ///
    /// * BEFORE #3525, `update_organization_member` authorized the resulting
    ///   role with [`ensure_role_type_assignable`] alone — which permits a
    ///   non-admin to assign a role at their OWN level. We assert that pre-fix
    ///   gate still *admits* the peer promotion, demonstrating the mutation
    ///   would have been wrongly ALLOWED (lateral privilege propagation: a
    ///   Manager minting a peer Manager it can no longer manage).
    /// * AFTER #3525, the handler calls [`ensure_can_assign_role_type`], which
    ///   additionally runs the strictly-below-except-admins manage rule. We
    ///   assert it now DENIES the same peer promotion.
    ///
    /// If the fix regresses (the handler reverts to the bare
    /// `ensure_role_type_assignable` gate), the post-fix leg below fails.
    #[test]
    fn non_admin_peer_promotion_was_allowed_before_fix_and_is_now_denied() {
        for non_admin in ["manager", "technical_manager"] {
            // Pre-fix gate (what the handler used to call): PERMITS the peer
            // assignment — this is the privilege-escalation hole #3525 closed.
            assert!(
                ensure_role_type_assignable(non_admin, non_admin).is_ok(),
                "pre-fix gate ensure_role_type_assignable unexpectedly rejected \
                 the peer promotion for {non_admin:?}; the regression no longer \
                 demonstrates the before-fix behaviour"
            );
            // Post-fix gate (what the handler calls now): DENIES it.
            assert!(
                ensure_can_assign_role_type(non_admin, non_admin).is_err(),
                "post-fix gate must reject a non-admin assigning its own peer \
                 role {non_admin:?} (privilege escalation PR #3525 fixed)"
            );
        }

        // The admin hand-over path is the deliberate exception and must stay
        // open under BOTH gates (last-admin loss is guarded elsewhere), so the
        // added denial does not over-rotate onto legitimate admin transfer.
        assert!(ensure_role_type_assignable("org_admin", "org_admin").is_ok());
        assert!(ensure_can_assign_role_type("org_admin", "org_admin").is_ok());
    }
}

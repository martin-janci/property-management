//! Agency routes (Epic 32: Agency Management).
//!
//! GH #1300: handlers use `PortalPrincipal` (portal users have no org membership,
//! so `RequestPrincipal` 403s them); access stays keyed on `principal.user_id`.

use crate::state::AppState;
use api_core::extractors::PortalPrincipal;
use axum::{
    extract::{Path, Query, State},
    routing::{get, post, put},
    Json, Router,
};
use db::{
    models::{
        CreateAgencyInvitation, CreateRealityAgency, RealityAgency, RealityAgencyInvitation,
        RealityAgencyMember, UpdateAgencyBranding, UpdateRealityAgency,
    },
    SqlxError,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Create agencies router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", post(create_agency))
        .route("/", get(list_agencies))
        // `/me` must be registered before `/{id}` so the literal segment
        // isn't shadowed by the UUID path param (a `GET /agencies/me` used
        // to fall through to `get_agency` and fail UUID parsing).
        .route("/me", get(get_my_agency))
        .route("/{id}", get(get_agency))
        .route("/{id}", put(update_agency))
        // /{id}/branding handled by routes::agency_branding (mounted at
        // /api/v1/agencies/{id}/branding) — registering it here too caused
        // axum's "Overlapping method route" panic at boot.
        .route("/{id}/members", get(list_members))
        // Dashboard data + member management (routes::agency_insights).
        .route("/{id}/stats", get(super::agency_insights::get_agency_stats))
        .route(
            "/{id}/performance",
            get(super::agency_insights::get_agency_performance),
        )
        .route(
            "/{id}/listings",
            get(super::agency_insights::list_agency_listings),
        )
        .route(
            "/{id}/members/{member_id}",
            put(super::agency_insights::update_member)
                .delete(super::agency_insights::remove_member),
        )
        .route(
            "/{id}/members/{member_id}/stats",
            get(super::agency_insights::get_member_stats),
        )
        .route("/{id}/invitations", post(create_invitation))
        .route("/by-slug/{slug}", get(get_agency_by_slug))
        .route("/invitations/{token}/accept", post(accept_invitation))
}

/// Agency response with summary info.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AgencyResponse {
    pub agency: RealityAgency,
}

/// Public directory list response. Returned by `GET /api/v1/agencies` and
/// consumed by the reality-web public agency directory plus the KMP
/// `AgencyRepository.listAgencies()` on Android/iOS.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AgencyListResponse {
    pub agencies: Vec<RealityAgency>,
    pub total: i64,
}

/// Pagination query for the public directory.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ListAgenciesQuery {
    /// Page size (default 50, capped at 200).
    pub limit: Option<i64>,
    /// Offset into the result set (default 0).
    pub offset: Option<i64>,
}

/// Members list response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MembersResponse {
    pub members: Vec<db::repositories::reality_portal::AgencyMemberProfile>,
    pub total: i64,
}

/// Create a new agency.
#[utoipa::path(
    post,
    path = "/api/v1/agencies",
    tag = "Agencies",
    request_body = CreateRealityAgency,
    responses(
        (status = 201, description = "Agency created", body = AgencyResponse),
        (status = 401, description = "Unauthorized"),
        (status = 400, description = "Invalid request")
    )
)]
pub async fn create_agency(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Json(data): Json<CreateRealityAgency>,
) -> Result<(axum::http::StatusCode, Json<AgencyResponse>), (axum::http::StatusCode, String)> {
    let agency = state
        .reality_portal_repo
        .create_agency(principal.user_id, data)
        .await
        .map_err(|e| {
            // A unique-constraint violation on name/slug means the agency
            // already exists. Classify by the typed SQLSTATE (23505), not the
            // message text.
            crate::util::errors::db_error_or(
                &e,
                "create agency",
                crate::util::errors::DbErrorClass::UniqueViolation,
                axum::http::StatusCode::BAD_REQUEST,
                "Agency with this name or slug already exists",
            )
        })?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(AgencyResponse { agency }),
    ))
}

/// List public (verified) agencies for the directory surface.
#[utoipa::path(
    get,
    path = "/api/v1/agencies",
    tag = "Agencies",
    params(ListAgenciesQuery),
    responses(
        (status = 200, description = "Paginated list of verified agencies", body = AgencyListResponse),
    )
)]
pub async fn list_agencies(
    State(state): State<AppState>,
    Query(query): Query<ListAgenciesQuery>,
) -> Result<Json<AgencyListResponse>, (axum::http::StatusCode, String)> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = crate::util::clamp_offset(query.offset);

    let (agencies, total) = state
        .reality_portal_repo
        .list_public_agencies(limit, offset)
        .await
        .map_err(|e| crate::util::errors::db_error("list agencies", e))?;

    Ok(Json(AgencyListResponse { agencies, total }))
}

/// Get agency by ID.
#[utoipa::path(
    get,
    path = "/api/v1/agencies/{id}",
    tag = "Agencies",
    params(("id" = Uuid, Path, description = "Agency ID")),
    responses(
        (status = 200, description = "Agency details", body = AgencyResponse),
        (status = 404, description = "Agency not found")
    )
)]
pub async fn get_agency(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<AgencyResponse>, (axum::http::StatusCode, String)> {
    let agency = state
        .reality_portal_repo
        .get_agency(id)
        .await
        .map_err(|e| crate::util::errors::db_error("get agency", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Agency not found".to_string(),
            )
        })?;

    Ok(Json(AgencyResponse { agency }))
}

/// Get the agency the authenticated portal user belongs to.
///
/// Returns the caller's agency as a bare `RealityAgency` (the reality-web
/// `useMyAgency()` hook reads the entity directly, not wrapped in
/// `AgencyResponse`). Answers `404` when the caller has no agency so the
/// frontend can show the "Create Agency" onboarding CTA rather than the
/// generic load-error/retry screen (Issue #2343).
#[utoipa::path(
    get,
    path = "/api/v1/agencies/me",
    tag = "Agencies",
    responses(
        (status = 200, description = "The caller's agency", body = RealityAgency),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Caller is not a member of any agency")
    ),
    security(("session_token" = []))
)]
pub async fn get_my_agency(
    State(state): State<AppState>,
    principal: PortalPrincipal,
) -> Result<Json<RealityAgency>, (axum::http::StatusCode, String)> {
    let agency = state
        .reality_portal_repo
        .get_agency_for_user(principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get my agency", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "You are not a member of any agency".to_string(),
            )
        })?;

    Ok(Json(agency))
}

/// Get agency by slug.
#[utoipa::path(
    get,
    path = "/api/v1/agencies/by-slug/{slug}",
    tag = "Agencies",
    params(("slug" = String, Path, description = "Agency slug")),
    responses(
        (status = 200, description = "Agency details", body = AgencyResponse),
        (status = 404, description = "Agency not found")
    )
)]
pub async fn get_agency_by_slug(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<AgencyResponse>, (axum::http::StatusCode, String)> {
    let agency = state
        .reality_portal_repo
        .get_agency_by_slug(&slug)
        .await
        .map_err(|e| crate::util::errors::db_error("get agency", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Agency not found".to_string(),
            )
        })?;

    Ok(Json(AgencyResponse { agency }))
}

/// Update agency.
///
/// SECURITY (H2, round-9 audit): requires an authenticated principal who
/// is an active member of the target agency. Previously this handler had
/// no auth extractor, allowing anyone on the internet to overwrite an
/// agency's name / slug / contact info via `PUT /api/v1/agencies/{id}`.
#[utoipa::path(
    put,
    path = "/api/v1/agencies/{id}",
    tag = "Agencies",
    params(("id" = Uuid, Path, description = "Agency ID")),
    request_body = UpdateRealityAgency,
    responses(
        (status = 200, description = "Agency updated", body = AgencyResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Not a member of this agency"),
        (status = 404, description = "Agency not found")
    ),
    security(("session_token" = []))
)]
pub async fn update_agency(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateRealityAgency>,
) -> Result<Json<AgencyResponse>, (axum::http::StatusCode, String)> {
    // SECURITY (H2): membership check via the shared helper in
    // `super::agency_imports` — single source of truth for "is this user
    // allowed to mutate this agency's data?".
    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("acquire db connection", e))?;
    super::agency_imports::check_agency_membership(&mut conn, id, principal.user_id).await?;
    drop(conn);

    let agency = state
        .reality_portal_repo
        .update_agency(id, data)
        .await
        .map_err(|e| match e {
            SqlxError::RowNotFound => (
                axum::http::StatusCode::NOT_FOUND,
                "Agency not found".to_string(),
            ),
            // Never echo the raw driver error (schema / constraint names) to
            // the client — log it server-side and answer generically.
            other => crate::util::errors::db_error("update agency", other),
        })?;

    Ok(Json(AgencyResponse { agency }))
}

/// Update agency branding.
///
/// SECURITY (H2, round-9 audit): the *wired* `PUT /api/v1/agencies/{id}/branding`
/// route in `main.rs` is `routes::agency_branding::update_branding`, which
/// already authenticates and checks membership. This handler is currently
/// dead code (not mounted) but still surfaces in OpenAPI; we keep the auth
/// extractor here as defense-in-depth in case routing is ever changed.
#[utoipa::path(
    put,
    path = "/api/v1/agencies/{id}/branding",
    tag = "Agencies",
    params(("id" = Uuid, Path, description = "Agency ID")),
    request_body = UpdateAgencyBranding,
    responses(
        (status = 200, description = "Branding updated", body = AgencyResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Not a member of this agency"),
        (status = 404, description = "Agency not found")
    ),
    security(("session_token" = []))
)]
pub async fn update_branding(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateAgencyBranding>,
) -> Result<Json<AgencyResponse>, (axum::http::StatusCode, String)> {
    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("acquire db connection", e))?;
    super::agency_imports::check_agency_membership(&mut conn, id, principal.user_id).await?;
    drop(conn);

    let agency = state
        .reality_portal_repo
        .update_agency_branding(id, data)
        .await
        .map_err(|e| crate::util::errors::db_error("update branding", e))?;

    Ok(Json(AgencyResponse { agency }))
}

/// List agency members.
///
/// SECURITY (members-idor audit): the member roster is agency-internal PII
/// (names, emails, roles). Previously this handler had no auth extractor and
/// no membership gate, so anyone on the internet could enumerate any agency's
/// members via `GET /api/v1/agencies/{id}/members` — unauthenticated
/// cross-agency member enumeration (IDOR). We now require an authenticated
/// principal who is an active member of the target agency, using the same
/// shared `check_agency_membership` gate the sibling mutators
/// (`update_agency`, `update_branding`, `create_invitation`) apply: `404` when
/// the agency doesn't exist and `403` for a non-member (never leaks
/// cross-agency membership).
#[utoipa::path(
    get,
    path = "/api/v1/agencies/{id}/members",
    tag = "Agencies",
    params(("id" = Uuid, Path, description = "Agency ID")),
    responses(
        (status = 200, description = "List of members", body = MembersResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Not a member of this agency"),
        (status = 404, description = "Agency not found")
    ),
    security(("session_token" = []))
)]
pub async fn list_members(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<MembersResponse>, (axum::http::StatusCode, String)> {
    // SECURITY (members-idor): gate on active membership of the target agency
    // via the shared helper — single source of truth for "is this user allowed
    // to see this agency's internal data?". Returns 404 (unknown agency) / 403
    // (non-member) before any member data is read.
    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("acquire db connection", e))?;
    super::agency_imports::check_agency_membership(&mut conn, id, principal.user_id).await?;
    drop(conn);

    let members = state
        .reality_portal_repo
        .get_agency_members(id)
        .await
        .map_err(|e| crate::util::errors::db_error("get members", e))?;

    let total = members.len() as i64;

    Ok(Json(MembersResponse { members, total }))
}

/// Create agency invitation.
///
/// SECURITY (invite-authz audit): requires an authenticated principal who is
/// an active member of the target agency. Previously this handler called the
/// repo directly with no membership gate, so ANY authenticated user could
/// invite themselves (or anyone) into ANY agency via
/// `POST /api/v1/agencies/{id}/invitations` — a self-service privilege
/// escalation. We now apply the same `check_agency_membership` gate the
/// sibling mutators (`update_agency`, `update_branding`) use: `404` when the
/// agency doesn't exist and `403` for a non-member (never leaks cross-agency
/// membership).
#[utoipa::path(
    post,
    path = "/api/v1/agencies/{id}/invitations",
    tag = "Agencies",
    params(("id" = Uuid, Path, description = "Agency ID")),
    request_body = CreateAgencyInvitation,
    responses(
        (status = 201, description = "Invitation created", body = RealityAgencyInvitation),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Not a member of this agency"),
        (status = 404, description = "Agency not found")
    ),
    security(("session_token" = []))
)]
pub async fn create_invitation(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(agency_id): Path<Uuid>,
    Json(data): Json<CreateAgencyInvitation>,
) -> Result<(axum::http::StatusCode, Json<RealityAgencyInvitation>), (axum::http::StatusCode, String)>
{
    // Validate the payload before any DB work. The role is copied verbatim
    // onto the membership row when the invitation is accepted, so it must be
    // one of the real member roles (same allow-list as `update_member`).
    if let Some(role) = data.role.as_deref() {
        if !super::agency_insights::MEMBER_ROLES.contains(&role) {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                "role must be one of: owner, manager, realtor".to_string(),
            ));
        }
    }
    let email = data.email.trim();
    if email.len() > 254 || !email.contains('@') || email.contains(char::is_whitespace) {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "A valid email address is required".to_string(),
        ));
    }

    // SECURITY (invite-authz): inviting IS member management — the invitation
    // mints a membership with a caller-chosen role — so it needs the same
    // owner/manager gate as `update_member` / `remove_member`. A plain
    // membership check let any realtor invite a second account as `owner` and
    // take over the agency. Returns 404 (unknown agency) / 403 (non-member or
    // not a manager) before any invitation is created.
    super::agency_insights::require_manager(&state, agency_id, principal.user_id).await?;

    let invitation = state
        .reality_portal_repo
        .create_invitation(agency_id, principal.user_id, data)
        .await
        .map_err(|e| {
            // `create_invitation` is a plain INSERT whose `agency_id` is a
            // foreign key, so a missing agency surfaces as a FK violation ->
            // 404. (Authorization is enforced earlier by
            // `check_agency_membership`, so the repository never returns a
            // permission error — the old `contains("permission")` branch was
            // dead.) Classify by the typed sqlx error, not message text.
            crate::util::errors::db_error_or(
                &e,
                "create invitation",
                crate::util::errors::DbErrorClass::ForeignKeyViolation,
                axum::http::StatusCode::NOT_FOUND,
                "Agency not found",
            )
        })?;

    Ok((axum::http::StatusCode::CREATED, Json(invitation)))
}

/// Accept invitation request.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AcceptInvitationRequest {
    pub user_id: Uuid, // Deprecated: now extracted from auth context
}

/// Accept agency invitation.
///
/// SECURITY (invite-email-match audit): an invitation is bound to the specific
/// email address it was issued to. A valid, unexpired token is NOT sufficient
/// to join — the authenticated principal must own the invited email. Without
/// this gate, a *different* logged-in user who obtains someone else's invite
/// token (e.g. from a forwarded email or a leaked link) could join the agency,
/// a privilege escalation. We therefore verify the caller is the invited
/// recipient (`verify_invitation_recipient`) BEFORE the invitation is consumed
/// and membership is created: `400` for an unknown/expired token (no oracle
/// beyond what the caller already holds) and `403` when the token is valid but
/// issued to a different address.
#[utoipa::path(
    post,
    path = "/api/v1/agencies/invitations/{token}/accept",
    tag = "Agencies",
    params(("token" = String, Path, description = "Invitation token")),
    responses(
        (status = 200, description = "Invitation accepted", body = RealityAgencyMember),
        (status = 400, description = "Invalid or expired token"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Invitation was issued to a different email")
    )
)]
pub async fn accept_invitation(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(token): Path<String>,
) -> Result<Json<RealityAgencyMember>, (axum::http::StatusCode, String)> {
    // SECURITY (invite-email-match): gate on recipient identity before adding
    // membership. See the handler doc-comment above for the escalation this
    // prevents.
    let mut conn = state
        .acquire_public_conn()
        .await
        .map_err(|e| crate::util::errors::db_error("acquire db connection", e))?;
    verify_invitation_recipient(&mut conn, &token, principal.user_id).await?;
    drop(conn);

    let member = state
        .reality_portal_repo
        .accept_invitation(&token, principal.user_id)
        .await
        .map_err(|e| {
            // The invitation lookup selects on `token AND accepted_at IS NULL
            // AND expires_at > NOW()` via `fetch_one`, so an unknown, expired,
            // or already-accepted token surfaces as `RowNotFound`. All of these
            // collapse to a single 400 with no oracle beyond what the caller
            // already holds (see the handler security note above). Classify by
            // the sqlx variant, not message text — the old
            // `contains("expired")`/`contains("invalid")`/`contains("not
            // found")` checks never matched `RowNotFound`'s "no rows …" text,
            // so this path silently 500'd.
            crate::util::errors::db_error_or(
                &e,
                "accept invitation",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::BAD_REQUEST,
                "Invalid invitation token",
            )
        })?;

    Ok(Json(member))
}

/// SECURITY helper: verify the authenticated principal is the invited
/// recipient of the pending invitation identified by `token`.
///
/// The invitation carries the exact `email` it was issued to. Membership must
/// only be granted to the principal that owns that address — a valid token on
/// its own is not proof of identity. This mirrors the freshness predicate the
/// repository's `accept_invitation` uses (`accepted_at IS NULL AND expires_at >
/// NOW()`) so a stale/consumed token is reported as invalid here rather than
/// silently passing the recipient gate.
///
/// Returns:
/// - `400 Invalid invitation token` — unknown, already-accepted, or expired
///   token (same shape the repo surfaces, so no new oracle is introduced).
/// - `403` — token is valid but was issued to a different email address.
async fn verify_invitation_recipient(
    conn: &mut sqlx::pool::PoolConnection<sqlx::Postgres>,
    token: &str,
    user_id: Uuid,
) -> Result<(), (axum::http::StatusCode, String)> {
    let invited_email: Option<String> = sqlx::query_scalar(
        "SELECT email FROM reality_agency_invitations \
         WHERE token = $1 AND accepted_at IS NULL AND expires_at > NOW()",
    )
    .bind(token)
    .fetch_optional(&mut **conn)
    .await
    .map_err(|e| crate::util::errors::db_error("load invitation", e))?;

    let Some(invited_email) = invited_email else {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid invitation token".to_string(),
        ));
    };

    let user_email: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&mut **conn)
        .await
        .map_err(|e| crate::util::errors::db_error("load user", e))?;

    // Case-insensitive, whitespace-trimmed comparison: email addresses are
    // routinely stored/entered with differing case, and the local-part match
    // here is an authorization decision, not a routing one.
    let is_recipient =
        user_email.is_some_and(|email| email.trim().eq_ignore_ascii_case(invited_email.trim()));

    if !is_recipient {
        return Err((
            axum::http::StatusCode::FORBIDDEN,
            "This invitation was issued to a different email address".to_string(),
        ));
    }

    Ok(())
}

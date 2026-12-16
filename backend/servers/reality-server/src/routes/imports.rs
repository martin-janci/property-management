//! Property Import routes (Epic 34: Property Import).
//!
//! GH #1300: handlers use `PortalPrincipal`, not `RequestPrincipal`. Reality
//! agencies are `principal_kind = 'public'` with no `organization_members` row
//! and reach the portal on a `PlatformHost`, so `RequestPrincipal` 403s them.
//! `PortalPrincipal` authenticates the JWT + re-derives kind without requiring
//! a tenant/membership; IDOR stays closed via `user_id` repo keying (PR #1297).

use crate::state::AppState;
use api_core::extractors::PortalPrincipal;
use axum::{
    extract::{Path, Query, State},
    routing::{get, post, put},
    Json, Router,
};
use common::url_validation::validate_external_url;
use db::models::{
    CreateFeedSubscription, CreatePortalImportJob, PortalImportJob, PortalImportJobWithStats,
    RealityFeedSubscription, UpdateFeedSubscription, UpdatePortalImportJob,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Create imports router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Import jobs
        .route("/jobs", get(list_import_jobs))
        .route("/jobs", post(create_import_job))
        .route("/jobs/{id}", get(get_import_job))
        .route("/jobs/{id}", put(update_import_job))
        .route("/jobs/{id}/start", post(start_import_job))
        .route("/jobs/{id}/cancel", post(cancel_import_job))
        // Feed subscriptions
        .route("/feeds", get(list_feeds))
        .route("/feeds", post(create_feed))
        .route("/feeds/{id}", get(get_feed))
        .route("/feeds/{id}", put(update_feed).delete(delete_feed))
        .route("/feeds/{id}/sync", post(sync_feed))
}

/// Resolve the agency the calling portal user belongs to (#1584).
///
/// Feed subscriptions are agency-scoped: they belong to the realtor's agency and
/// are shared across the agency's members, not keyed on the individual user.
/// Returns 403 when the caller is a member of no agency (they cannot own feeds).
/// Previously the feed handlers passed `principal.user_id` straight into the
/// `agency_id`-keyed repo methods, which (a) only worked because tests registered
/// agency UUIDs as users and (b) hid an agency's feeds from its other members.
async fn resolve_agency(
    state: &AppState,
    user_id: Uuid,
) -> Result<Uuid, (axum::http::StatusCode, String)> {
    state
        .reality_portal_repo
        .get_active_agency_for_user(user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("resolve agency", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::FORBIDDEN,
                "You are not a member of any agency".to_string(),
            )
        })
}

/// Import jobs list response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ImportJobsResponse {
    pub jobs: Vec<PortalImportJobWithStats>,
    pub total: i64,
}

/// Single import job response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ImportJobResponse {
    pub job: PortalImportJob,
}

/// Import jobs query parameters.
#[derive(Debug, Deserialize, IntoParams, ToSchema)]
pub struct ImportJobsQuery {
    pub status: Option<String>,
    /// Page size (default 20, clamped to `1..=100` before reaching SQL).
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}

/// Feed subscriptions list response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FeedsResponse {
    pub feeds: Vec<RealityFeedSubscription>,
    pub total: i64,
}

/// Single feed response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FeedResponse {
    pub feed: RealityFeedSubscription,
}

/// List import jobs for the current user/agency.
#[utoipa::path(
    get,
    path = "/api/v1/imports/jobs",
    tag = "Imports",
    params(ImportJobsQuery),
    responses(
        (status = 200, description = "List of import jobs", body = ImportJobsResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_import_jobs(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Query(query): Query<ImportJobsQuery>,
) -> Result<Json<ImportJobsResponse>, (axum::http::StatusCode, String)> {
    // Clamp the caller-supplied `limit` before it reaches SQL: a negative value
    // binds into `LIMIT $3` as `LIMIT -1`, which Postgres rejects (surfacing as a
    // 500), and an arbitrarily large value is a resource-exhaustion vector. The
    // `1..=100` cap (`MAX_LIST_LIMIT`) is centralised in `crate::util` and shared
    // with the sibling portal list handlers.
    let limit = crate::util::clamp_list_limit(query.limit, 20);
    let jobs = state
        .reality_portal_repo
        .list_import_jobs(
            principal.user_id,
            query.status.clone(),
            limit,
            crate::util::clamp_offset_i32(query.offset),
        )
        .await
        .map_err(|e| crate::util::errors::db_error("list import jobs", e))?;

    // `total` must be the full count of matching rows (over the same filter,
    // ignoring limit/offset) so clients can paginate — not the length of the
    // current page.
    let total = state
        .reality_portal_repo
        .count_import_jobs(principal.user_id, query.status)
        .await
        .map_err(|e| crate::util::errors::db_error("count import jobs", e))?;

    Ok(Json(ImportJobsResponse { jobs, total }))
}

/// Create a new import job.
#[utoipa::path(
    post,
    path = "/api/v1/imports/jobs",
    tag = "Imports",
    request_body = CreatePortalImportJob,
    responses(
        (status = 201, description = "Import job created", body = ImportJobResponse),
        (status = 401, description = "Unauthorized"),
        (status = 400, description = "Invalid request")
    )
)]
pub async fn create_import_job(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Json(data): Json<CreatePortalImportJob>,
) -> Result<(axum::http::StatusCode, Json<ImportJobResponse>), (axum::http::StatusCode, String)> {
    // SECURITY: reject SSRF-prone source URLs at submission time (parity with
    // `agency_imports`). A domain that passes this static check can still
    // resolve to a private IP (DNS rebinding) — the import worker must
    // re-validate at fetch time: connect only to IPs passed by
    // `common::url_validation::validate_resolved_addrs`, and re-check every
    // redirect hop with `common::url_validation::validate_redirect_hop`.
    if let Some(url) = data.source_url.as_deref() {
        if let Err(err) = validate_external_url(url) {
            return Err((axum::http::StatusCode::BAD_REQUEST, err.to_string()));
        }
    }

    // SECURITY: `agency_id` comes from the request body and is stored on the
    // job verbatim; the agency import history (`GET /agencies/{id}/imports`)
    // lists every job carrying that id. Without a membership check any portal
    // user could plant jobs in another agency's history. 404 for an unknown
    // agency, 403 for a non-member (same gate as the agency-scoped endpoints).
    if let Some(agency_id) = data.agency_id {
        let mut conn = state
            .acquire_public_conn()
            .await
            .map_err(|e| crate::util::errors::db_error("acquire db connection", e))?;
        super::agency_imports::check_agency_membership(&mut conn, agency_id, principal.user_id)
            .await?;
    }

    let job = state
        .reality_portal_repo
        .create_import_job(principal.user_id, data)
        .await
        .map_err(|e| crate::util::errors::db_error("create import job", e))?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ImportJobResponse { job }),
    ))
}

/// Get import job by ID.
#[utoipa::path(
    get,
    path = "/api/v1/imports/jobs/{id}",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Import job ID")),
    responses(
        (status = 200, description = "Import job details", body = ImportJobResponse),
        (status = 404, description = "Job not found")
    )
)]
pub async fn get_import_job(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<ImportJobResponse>, (axum::http::StatusCode, String)> {
    let job = state
        .reality_portal_repo
        .get_import_job(id, principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get import job", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Import job not found".to_string(),
            )
        })?;

    Ok(Json(ImportJobResponse { job }))
}

/// Update import job.
#[utoipa::path(
    put,
    path = "/api/v1/imports/jobs/{id}",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Import job ID")),
    request_body = UpdatePortalImportJob,
    responses(
        (status = 200, description = "Job updated", body = ImportJobResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Job not found")
    )
)]
pub async fn update_import_job(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdatePortalImportJob>,
) -> Result<Json<ImportJobResponse>, (axum::http::StatusCode, String)> {
    // SECURITY: reject SSRF-prone source URLs at submission time (parity with
    // `agency_imports` and `create_import_job`). A domain that passes this
    // static check can still resolve to a private IP (DNS rebinding) — the
    // import worker must re-validate at fetch time: connect only to IPs passed
    // by `common::url_validation::validate_resolved_addrs`, and re-check every
    // redirect hop with `common::url_validation::validate_redirect_hop`.
    if let Some(url) = data.source_url.as_deref() {
        if let Err(err) = validate_external_url(url) {
            return Err((axum::http::StatusCode::BAD_REQUEST, err.to_string()));
        }
    }

    let job = state
        .reality_portal_repo
        .update_import_job(id, principal.user_id, data)
        .await
        .map_err(|e| {
            // Map RowNotFound → 404; everything else is logged server-side and
            // returned as a generic 500. Never serialize the raw sqlx::Error
            // into the internet-facing body (it carries column/constraint names
            // and pool/TLS state). See `crate::util::errors`.
            crate::util::errors::db_error_or(
                &e,
                "update import job",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::NOT_FOUND,
                "Import job not found",
            )
        })?;

    Ok(Json(ImportJobResponse { job }))
}

/// Start processing an import job.
#[utoipa::path(
    post,
    path = "/api/v1/imports/jobs/{id}/start",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Import job ID")),
    responses(
        (status = 200, description = "Job started", body = ImportJobResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Job not found"),
        (status = 409, description = "Job already running or completed")
    )
)]
pub async fn start_import_job(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<ImportJobResponse>, (axum::http::StatusCode, String)> {
    let job = state
        .reality_portal_repo
        .start_import_job(id, principal.user_id)
        .await
        .map_err(|e| {
            crate::util::errors::db_error_or(
                &e,
                "start import job",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::NOT_FOUND,
                "Import job not found",
            )
        })?;

    Ok(Json(ImportJobResponse { job }))
}

/// Cancel an import job.
#[utoipa::path(
    post,
    path = "/api/v1/imports/jobs/{id}/cancel",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Import job ID")),
    responses(
        (status = 200, description = "Job cancelled", body = ImportJobResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Job not found")
    )
)]
pub async fn cancel_import_job(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<ImportJobResponse>, (axum::http::StatusCode, String)> {
    let job = state
        .reality_portal_repo
        .cancel_import_job(id, principal.user_id)
        .await
        .map_err(|e| {
            crate::util::errors::db_error_or(
                &e,
                "cancel import job",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::NOT_FOUND,
                "Import job not found",
            )
        })?;

    Ok(Json(ImportJobResponse { job }))
}

/// List feed subscriptions.
#[utoipa::path(
    get,
    path = "/api/v1/imports/feeds",
    tag = "Imports",
    responses(
        (status = 200, description = "List of feeds", body = FeedsResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_feeds(
    State(state): State<AppState>,
    principal: PortalPrincipal,
) -> Result<Json<FeedsResponse>, (axum::http::StatusCode, String)> {
    let agency_id = resolve_agency(&state, principal.user_id).await?;
    let feeds = state
        .reality_portal_repo
        .list_feed_subscriptions(agency_id)
        .await
        .map_err(|e| crate::util::errors::db_error("list feed subscriptions", e))?;

    let total = feeds.len() as i64;

    Ok(Json(FeedsResponse { feeds, total }))
}

/// Create a new feed subscription.
#[utoipa::path(
    post,
    path = "/api/v1/imports/feeds",
    tag = "Imports",
    request_body = CreateFeedSubscription,
    responses(
        (status = 201, description = "Feed created", body = FeedResponse),
        (status = 401, description = "Unauthorized"),
        (status = 400, description = "Invalid request")
    )
)]
pub async fn create_feed(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Json(data): Json<CreateFeedSubscription>,
) -> Result<(axum::http::StatusCode, Json<FeedResponse>), (axum::http::StatusCode, String)> {
    // SECURITY (SSRF): reject SSRF-prone feed URLs at submission time — parity
    // with the import-job handlers (`create_import_job` / `update_import_job`).
    // A feed subscription's `feed_url` is fetched server-side by the feed sync
    // path (`sync_feed` / scheduled sync), so persisting an unvalidated URL is
    // an SSRF vector onto internal / cloud-metadata hosts (e.g.
    // `http://169.254.169.254/`, `file://`, private/loopback ranges). A domain
    // that passes this static check can still resolve to a private IP (DNS
    // rebinding) — the sync worker must re-validate at fetch time: connect only
    // to IPs passed by `common::url_validation::validate_resolved_addrs`, and
    // re-check every redirect hop with
    // `common::url_validation::validate_redirect_hop`.
    if let Err(err) = validate_external_url(&data.feed_url) {
        return Err((axum::http::StatusCode::BAD_REQUEST, err.to_string()));
    }

    let agency_id = resolve_agency(&state, principal.user_id).await?;
    let feed = state
        .reality_portal_repo
        .create_feed_subscription(agency_id, data)
        .await
        .map_err(|e| crate::util::errors::db_error("create feed subscription", e))?;

    Ok((axum::http::StatusCode::CREATED, Json(FeedResponse { feed })))
}

/// Get feed subscription by ID.
#[utoipa::path(
    get,
    path = "/api/v1/imports/feeds/{id}",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Feed ID")),
    responses(
        (status = 200, description = "Feed details", body = FeedResponse),
        (status = 404, description = "Feed not found")
    )
)]
pub async fn get_feed(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<FeedResponse>, (axum::http::StatusCode, String)> {
    let agency_id = resolve_agency(&state, principal.user_id).await?;
    let feed = state
        .reality_portal_repo
        .get_feed_subscription(id, agency_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get feed subscription", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Feed not found".to_string(),
            )
        })?;

    Ok(Json(FeedResponse { feed }))
}

/// Update feed subscription.
#[utoipa::path(
    put,
    path = "/api/v1/imports/feeds/{id}",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Feed ID")),
    request_body = UpdateFeedSubscription,
    responses(
        (status = 200, description = "Feed updated", body = FeedResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Feed not found")
    )
)]
pub async fn update_feed(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(data): Json<UpdateFeedSubscription>,
) -> Result<Json<FeedResponse>, (axum::http::StatusCode, String)> {
    // SECURITY (SSRF): re-validate a changed feed_url on update too — it is
    // fetched server-side by the sync path, so an update is just as much an
    // SSRF vector as create. See `create_feed` for the fetch-time
    // (DNS-rebinding / redirect-hop) re-validation the sync worker must do.
    if let Some(url) = data.feed_url.as_deref() {
        if let Err(err) = validate_external_url(url) {
            return Err((axum::http::StatusCode::BAD_REQUEST, err.to_string()));
        }
    }

    let agency_id = resolve_agency(&state, principal.user_id).await?;
    let feed = state
        .reality_portal_repo
        .update_feed_subscription(id, agency_id, data)
        .await
        .map_err(|e| {
            crate::util::errors::db_error_or(
                &e,
                "update feed subscription",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::NOT_FOUND,
                "Feed not found",
            )
        })?;

    Ok(Json(FeedResponse { feed }))
}

/// Delete a feed subscription.
#[utoipa::path(
    delete,
    path = "/api/v1/imports/feeds/{id}",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Feed ID")),
    responses(
        (status = 204, description = "Feed deleted"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Caller is not a member of any agency"),
        (status = 404, description = "Feed not found")
    )
)]
pub async fn delete_feed(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    let agency_id = resolve_agency(&state, principal.user_id).await?;
    let deleted = state
        .reality_portal_repo
        .delete_feed_subscription(id, agency_id)
        .await
        .map_err(|e| crate::util::errors::db_error("delete feed subscription", e))?;
    if !deleted {
        return Err((
            axum::http::StatusCode::NOT_FOUND,
            "Feed not found".to_string(),
        ));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Trigger immediate sync for a feed.
#[utoipa::path(
    post,
    path = "/api/v1/imports/feeds/{id}/sync",
    tag = "Imports",
    params(("id" = Uuid, Path, description = "Feed ID")),
    responses(
        (status = 200, description = "Sync triggered", body = FeedResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Feed not found")
    )
)]
pub async fn sync_feed(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<FeedResponse>, (axum::http::StatusCode, String)> {
    let agency_id = resolve_agency(&state, principal.user_id).await?;
    let feed = state
        .reality_portal_repo
        .trigger_feed_sync(id, agency_id)
        .await
        .map_err(|e| {
            crate::util::errors::db_error_or(
                &e,
                "trigger feed sync",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::NOT_FOUND,
                "Feed not found",
            )
        })?;

    Ok(Json(FeedResponse { feed }))
}

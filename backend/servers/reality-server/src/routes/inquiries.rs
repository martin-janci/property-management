//! Inquiries routes - contact and viewing requests.
//!
//! Handles listing inquiries, contact forms, and viewing scheduling.
//! GH #1300: handlers use `PortalPrincipal` (portal users have no org membership,
//! so `RequestPrincipal` 403s them); access stays keyed on `principal.user_id`.

use crate::handlers::inquiries::{InquiriesHandler, InquiryResult};
use crate::state::AppState;
use api_core::extractors::{OptionalPortalPrincipal, PortalPrincipal};
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use db::models::{
    CreateListingInquiry, ListingInquiry, ScheduleViewing, SendInquiryMessage, ViewingSchedule,
};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Input hygiene constants (H6)
// ---------------------------------------------------------------------------
// `respond_to_inquiry` already caps at 5000; mirror the same for the
// public-anonymous initial submit (`send_contact_message`, `request_viewing`)
// so unauthenticated traffic cannot upload arbitrary-size payloads.
const MAX_INQUIRY_MESSAGE_LEN: usize = 5000;
const MAX_INQUIRY_NAME_LEN: usize = 200;
const MAX_INQUIRY_EMAIL_LEN: usize = 320; // RFC 5321 max
const MAX_INQUIRY_PHONE_LEN: usize = 32;
const MAX_INQUIRY_PREFERRED_TIMES: usize = 20;
const MAX_INQUIRY_PREFERRED_TIME_LEN: usize = 200;

/// Apply length caps to a public-submitted inquiry payload. Returns a generic
/// error message that does NOT echo the user-submitted string back (avoids
/// reflected XSS if a frontend ever renders error bodies as HTML).
fn validate_inquiry_lengths(
    name: &str,
    email: &str,
    phone: Option<&str>,
    message: &str,
) -> Result<(), &'static str> {
    if name.chars().count() > MAX_INQUIRY_NAME_LEN {
        return Err("Name is too long");
    }
    if email.chars().count() > MAX_INQUIRY_EMAIL_LEN {
        return Err("Email is too long");
    }
    if let Some(p) = phone {
        if p.chars().count() > MAX_INQUIRY_PHONE_LEN {
            return Err("Phone is too long");
        }
    }
    if message.chars().count() > MAX_INQUIRY_MESSAGE_LEN {
        return Err("Message is too long (max 5000 characters)");
    }
    Ok(())
}

/// Validate an inquiry **response** body, shared by every respond endpoint
/// (`POST /inquiries/{id}/respond` and `POST /realtors/inquiries/{id}/respond`)
/// so the two guards cannot drift apart. Rejects an empty-after-trim body and a
/// body longer than [`MAX_INQUIRY_MESSAGE_LEN`] characters, each with a `400`
/// tuple error ready to `?`-propagate from an Axum handler. Counts Unicode
/// scalar values (`chars()`), not bytes, so multibyte input isn't penalised.
pub(crate) fn validate_inquiry_message(
    message: &str,
) -> Result<(), (axum::http::StatusCode, String)> {
    if message.trim().is_empty() {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Message is required".to_string(),
        ));
    }
    if message.chars().count() > MAX_INQUIRY_MESSAGE_LEN {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Message must be less than 5000 characters".to_string(),
        ));
    }
    Ok(())
}

/// Derive a stable, **spoof-resistant** per-client bucket key for the anonymous
/// inquiry throttle.
///
/// reality-server sits behind a known chain of `trusted_hops` reverse proxies,
/// so the peer socket is the innermost proxy, not the visitor. We therefore
/// read the client address from `X-Forwarded-For` — but the LEFTMOST hop is
/// attacker-controlled: a client can send `X-Forwarded-For: 1.2.3.4` and our
/// proxy simply appends the real peer to the right. Trusting the leftmost hop
/// lets an attacker mint unlimited distinct keys (bypassing the throttle) or
/// frame another IP. Instead we count `trusted_hops` from the RIGHT: each
/// trusted proxy appended exactly one entry, so the entry our OUTERMOST trusted
/// proxy wrote — index `len - trusted_hops` — is the address it actually
/// observed for its peer, i.e. the real client. Everything an attacker injects
/// sits to the left of that and is ignored.
///
/// Fail-safe: if the header is absent, unparsable, or has FEWER hops than the
/// trusted chain should have produced (a sign of a misconfigured proxy or a
/// direct connection bypassing it), we do NOT fall back to an attacker-chosen
/// value — we collapse to a single shared `"unknown"` bucket that is throttled
/// collectively. Never fail-open. The chosen address is hashed into a `Uuid`
/// (the key type of the reused `TenantRateLimiterSet`) so no raw IP is stored.
///
/// `trusted_hops` MUST match the real deployment topology
/// (`INQUIRY_TRUSTED_PROXY_HOPS`, default 1). If a proxy is added/removed in
/// front of reality-server, update that env var or the key derivation degrades:
/// too-low trusts an attacker-supplied hop; too-high collapses everyone into
/// the shared bucket (safe but over-throttling).
pub(crate) fn client_ip_bucket(headers: &HeaderMap, trusted_hops: usize) -> Uuid {
    let trusted_hops = trusted_hops.max(1);

    let client = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|xff| {
            let hops: Vec<&str> = xff
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            // Need at least `trusted_hops` entries; the outermost trusted proxy
            // wrote index `len - trusted_hops`. Fewer entries ⇒ topology
            // mismatch ⇒ fail safe (return None → shared "unknown" bucket).
            hops.len()
                .checked_sub(trusted_hops)
                .and_then(|idx| hops.get(idx).copied())
        })
        .unwrap_or("unknown");

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    client.hash(&mut hasher);
    // High half is a fixed namespace tag so these IP buckets never collide
    // with real org UUIDs (they live in a separate limiter set regardless).
    Uuid::from_u64_pair(0x0000_0000_494e_5150, hasher.finish())
}

/// Enforce the per-IP anonymous inquiry throttle. Returns `Err(429)` when the
/// client has exceeded the quota (see `AppState::inquiry_rate_limiters`),
/// constructing/​matching `InquiryResult::RateLimited` so the abuse control is
/// live rather than dead code.
async fn enforce_inquiry_rate_limit(
    state: &AppState,
    headers: &HeaderMap,
    listing_id: Uuid,
) -> Result<(), (axum::http::StatusCode, String)> {
    let key = client_ip_bucket(headers, state.inquiry_trusted_proxy_hops);
    let decision = state.inquiry_rate_limiters.check(key).await;
    match InquiriesHandler::rate_limit_result(decision) {
        Some(InquiryResult::RateLimited) => {
            tracing::warn!(%listing_id, "Anonymous inquiry rate limit tripped");
            Err((
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Too many requests. Please try again in a minute.".to_string(),
            ))
        }
        _ => Ok(()),
    }
}

/// Map the shared [`InquiriesHandler::create_inquiry`] result onto the public
/// contact/viewing HTTP surface, returning the new inquiry id on success.
///
/// Both anonymous POST routes (`send_contact_message`, `request_viewing`) now
/// create through the handler rather than calling the repository directly, so
/// the best-effort realtor notification fires via the handler's
/// [`InquiryNotifier`](crate::handlers::inquiries::InquiryNotifier) seam. This
/// helper hoists the single `InquiryResult` → status mapping both routes share
/// and keeps it unit-testable without a database. `ctx` labels the server-side
/// log line for the database-error branch.
fn inquiry_result_to_id(
    ctx: &str,
    result: InquiryResult,
) -> Result<Uuid, (axum::http::StatusCode, String)> {
    match result {
        InquiryResult::Created(inquiry) => Ok(inquiry.id),
        // The route already resolved the realtor from an ACTIVE listing before
        // calling the handler, so a foreign-key failure here means the
        // listing/realtor vanished concurrently — surface it as the same 404
        // the pre-wiring code returned for a missing listing.
        InquiryResult::ListingNotFound | InquiryResult::RealtorNotFound => Err((
            axum::http::StatusCode::NOT_FOUND,
            "Listing not found".to_string(),
        )),
        InquiryResult::ValidationFailed(errors) => {
            let errors: Vec<String> = errors.iter().map(|e| e.message.clone()).collect();
            Err((axum::http::StatusCode::BAD_REQUEST, errors.join(", ")))
        }
        // `create_inquiry` never returns `RateLimited` (the per-IP throttle runs
        // earlier, at the route layer, via `enforce_inquiry_rate_limit`). Map it
        // defensively rather than panic if a future change routes it here.
        InquiryResult::RateLimited => Err((
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "Too many requests. Please try again in a minute.".to_string(),
        )),
        InquiryResult::DatabaseError(e) => Err(crate::util::errors::db_error(ctx, e)),
    }
}

/// Create inquiries router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Public routes (no auth required)
        .route("/contact/{listing_id}", post(send_contact_message))
        .route("/viewing/{listing_id}", post(request_viewing))
        // Authenticated routes
        .route("/", get(list_my_inquiries))
        // Buyer-axis listing: inquiries the authenticated buyer submitted.
        // Must be registered before `/{id}` so `mine` is not captured as an id.
        .route("/mine", get(list_buyer_inquiries))
        // Buyer side of a single inquiry: detail, follow-up reply, cancel a
        // viewing request. Scoped on the submitting buyer's `user_id`.
        .route("/mine/{id}", get(get_buyer_inquiry))
        .route("/mine/{id}/messages", post(buyer_reply))
        .route("/mine/{id}/cancel", post(cancel_buyer_viewing))
        .route("/{id}", get(get_inquiry))
        .route("/{id}/read", put(mark_as_read))
        .route("/{id}/respond", post(respond_to_inquiry))
        // Realtor schedules a confirmed viewing off one of their own inquiries.
        .route("/{id}/schedule-viewing", post(schedule_viewing))
}

/// Contact message request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ContactMessageRequest {
    /// Sender's name
    pub name: String,
    /// Sender's email
    pub email: String,
    /// Sender's phone (optional)
    pub phone: Option<String>,
    /// Message content
    pub message: String,
    /// Preferred contact method
    pub preferred_contact: Option<String>,
}

/// Contact message response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ContactMessageResponse {
    /// Success message
    pub message: String,
    /// Inquiry ID
    pub inquiry_id: Uuid,
}

/// Viewing request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ViewingRequest {
    /// Requester's name
    pub name: String,
    /// Requester's email
    pub email: String,
    /// Requester's phone
    pub phone: Option<String>,
    /// Preferred viewing times
    pub preferred_times: Option<Vec<String>>,
    /// Additional message
    pub message: Option<String>,
}

/// Viewing request response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ViewingRequestResponse {
    /// Success message
    pub message: String,
    /// Inquiry ID
    pub inquiry_id: Uuid,
}

/// Inquiry list query parameters.
#[derive(Debug, Deserialize, IntoParams)]
pub struct InquiryListQuery {
    /// Filter by status (new, read, responded, closed)
    pub status: Option<String>,
    /// Page number
    pub page: Option<i32>,
    /// Page size
    pub limit: Option<i32>,
}

/// Inquiry list response.
#[derive(Debug, Serialize, ToSchema)]
pub struct InquiryListResponse {
    /// List of inquiries
    pub inquiries: Vec<ListingInquiry>,
    /// Total count
    pub total: i64,
    /// Current page
    pub page: i32,
    /// Page size
    pub limit: i32,
}

/// Inquiry detail response.
#[derive(Debug, Serialize, ToSchema)]
pub struct InquiryDetailResponse {
    /// Inquiry details
    pub inquiry: ListingInquiry,
    /// Conversation messages
    pub messages: Vec<InquiryMessageResponse>,
}

/// Inquiry message in conversation.
#[derive(Debug, Serialize, ToSchema)]
pub struct InquiryMessageResponse {
    /// Message ID
    pub id: Uuid,
    /// Sender type (user, realtor)
    pub sender_type: String,
    /// Message content
    pub message: String,
    /// Sent at
    pub created_at: String,
}

/// Send contact message to listing realtor.
#[utoipa::path(
    post,
    path = "/api/v1/inquiries/contact/{listing_id}",
    tag = "Inquiries",
    params(("listing_id" = Uuid, Path, description = "Listing ID")),
    request_body = ContactMessageRequest,
    responses(
        (status = 201, description = "Message sent", body = ContactMessageResponse),
        (status = 400, description = "Invalid input"),
        (status = 404, description = "Listing not found")
    )
)]
pub async fn send_contact_message(
    State(state): State<AppState>,
    OptionalPortalPrincipal(principal): OptionalPortalPrincipal,
    Path(listing_id): Path<Uuid>,
    headers: HeaderMap,
    Json(req): Json<ContactMessageRequest>,
) -> Result<(axum::http::StatusCode, Json<ContactMessageResponse>), (axum::http::StatusCode, String)>
{
    // Per-IP throttle FIRST: an anonymous flood must be rejected before any
    // validation, DB connection, listing lookup, row insert, or realtor
    // notification (the spam / DB-exhaustion vector this endpoint exposed).
    enforce_inquiry_rate_limit(&state, &headers, listing_id).await?;

    // H6: length caps before semantic validation — reject oversize bodies
    // before they bloat the request body / DB row.
    if let Err(msg) =
        validate_inquiry_lengths(&req.name, &req.email, req.phone.as_deref(), &req.message)
    {
        return Err((axum::http::StatusCode::BAD_REQUEST, msg.to_string()));
    }

    // Validate contact info
    let validation = crate::handlers::inquiries::InquiriesHandler::validate_contact(
        &req.name,
        &req.email,
        req.phone.as_deref(),
        &req.message,
    );

    if !validation.is_valid {
        let errors: Vec<String> = validation
            .errors
            .iter()
            .map(|e| e.message.clone())
            .collect();
        return Err((axum::http::StatusCode::BAD_REQUEST, errors.join(", ")));
    }

    // Public endpoint: acquire a connection and clear any stale RLS context
    // before looking up the listing's realtor. Detailed errors are logged
    // server-side; clients only see a generic 500 message.
    let mut conn = state.acquire_public_conn().await.map_err(|e| {
        tracing::error!(%listing_id, error = %e, "Failed to acquire db connection");
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    })?;
    let listing = sqlx::query_as::<_, (Uuid,)>(
        "SELECT created_by FROM listings WHERE id = $1 AND status = 'active'",
    )
    .bind(listing_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(%listing_id, error = %e, "Failed to query listing");
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    })?;

    let realtor_id = match listing {
        Some((created_by,)) => created_by,
        None => {
            return Err((
                axum::http::StatusCode::NOT_FOUND,
                "Listing not found".to_string(),
            ));
        }
    };

    // A signed-in buyer's inquiry is linked to their account so it shows up
    // in `GET /inquiries/mine`; anonymous submissions stay unlinked.
    let buyer_id = principal.map(|p| p.user_id);

    let inquiry_data = CreateListingInquiry {
        name: req.name,
        email: req.email,
        phone: req.phone,
        message: req.message,
        inquiry_type: Some("info".to_string()),
        preferred_contact: req.preferred_contact,
        preferred_time: None,
    };

    // Create through the shared handler (not the repo directly) so the
    // best-effort new-inquiry notification fires for the realtor.
    let inquiry_id = inquiry_result_to_id(
        "send contact message",
        state
            .inquiries_handler
            .create_inquiry(listing_id, realtor_id, buyer_id, inquiry_data)
            .await,
    )?;

    tracing::info!(
        inquiry_id = %inquiry_id,
        listing_id = %listing_id,
        "Contact message sent"
    );

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ContactMessageResponse {
            message: "Your message has been sent. The realtor will respond soon.".to_string(),
            inquiry_id,
        }),
    ))
}

/// Request a viewing for a listing.
#[utoipa::path(
    post,
    path = "/api/v1/inquiries/viewing/{listing_id}",
    tag = "Inquiries",
    params(("listing_id" = Uuid, Path, description = "Listing ID")),
    request_body = ViewingRequest,
    responses(
        (status = 201, description = "Viewing requested", body = ViewingRequestResponse),
        (status = 400, description = "Invalid input"),
        (status = 404, description = "Listing not found")
    )
)]
pub async fn request_viewing(
    State(state): State<AppState>,
    OptionalPortalPrincipal(principal): OptionalPortalPrincipal,
    Path(listing_id): Path<Uuid>,
    headers: HeaderMap,
    Json(req): Json<ViewingRequest>,
) -> Result<(axum::http::StatusCode, Json<ViewingRequestResponse>), (axum::http::StatusCode, String)>
{
    // Per-IP throttle FIRST (same anonymous abuse vector as the contact form).
    enforce_inquiry_rate_limit(&state, &headers, listing_id).await?;

    // H6: cap fields BEFORE we concatenate them into the outgoing message.
    if req.name.chars().count() > MAX_INQUIRY_NAME_LEN {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Name is too long".to_string(),
        ));
    }
    if req.email.chars().count() > MAX_INQUIRY_EMAIL_LEN {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Email is too long".to_string(),
        ));
    }
    if let Some(ref phone) = req.phone {
        if phone.chars().count() > MAX_INQUIRY_PHONE_LEN {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                "Phone is too long".to_string(),
            ));
        }
    }
    if let Some(ref m) = req.message {
        if m.chars().count() > MAX_INQUIRY_MESSAGE_LEN {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                "Message is too long (max 5000 characters)".to_string(),
            ));
        }
    }
    if let Some(ref times) = req.preferred_times {
        if times.len() > MAX_INQUIRY_PREFERRED_TIMES {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                format!(
                    "At most {} preferred times allowed",
                    MAX_INQUIRY_PREFERRED_TIMES
                ),
            ));
        }
        for t in times.iter() {
            if t.chars().count() > MAX_INQUIRY_PREFERRED_TIME_LEN {
                return Err((
                    axum::http::StatusCode::BAD_REQUEST,
                    "Preferred time entry is too long".to_string(),
                ));
            }
        }
    }

    // The first requested slot goes into the structured `preferred_time`
    // column (VARCHAR(50)) so clients can show it without parsing the
    // message; the full list stays in the message body.
    let preferred_time = req
        .preferred_times
        .as_ref()
        .and_then(|times| times.iter().map(|t| t.trim()).find(|t| !t.is_empty()))
        .map(|t| t.chars().take(50).collect::<String>());

    // Build message with preferred times
    let message = if let Some(times) = &req.preferred_times {
        format!(
            "{}\n\nPreferred viewing times:\n{}",
            req.message
                .as_deref()
                .unwrap_or("I would like to schedule a viewing."),
            times.join("\n")
        )
    } else {
        req.message
            .unwrap_or_else(|| "I would like to schedule a viewing.".to_string())
    };

    // Validate contact info
    let validation = crate::handlers::inquiries::InquiriesHandler::validate_contact(
        &req.name,
        &req.email,
        req.phone.as_deref(),
        &message,
    );

    if !validation.is_valid {
        let errors: Vec<String> = validation
            .errors
            .iter()
            .map(|e| e.message.clone())
            .collect();
        return Err((axum::http::StatusCode::BAD_REQUEST, errors.join(", ")));
    }

    // Public endpoint: acquire a connection and clear any stale RLS context
    // before looking up the listing's realtor. Detailed errors are logged
    // server-side; clients only see a generic 500 message.
    let mut conn = state.acquire_public_conn().await.map_err(|e| {
        tracing::error!(%listing_id, error = %e, "Failed to acquire db connection");
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    })?;
    let listing = sqlx::query_as::<_, (Uuid,)>(
        "SELECT created_by FROM listings WHERE id = $1 AND status = 'active'",
    )
    .bind(listing_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| {
        tracing::error!(%listing_id, error = %e, "Failed to query listing");
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error".to_string(),
        )
    })?;

    let realtor_id = match listing {
        Some((created_by,)) => created_by,
        None => {
            return Err((
                axum::http::StatusCode::NOT_FOUND,
                "Listing not found".to_string(),
            ));
        }
    };

    // A signed-in buyer's inquiry is linked to their account so it shows up
    // in `GET /inquiries/mine`; anonymous submissions stay unlinked.
    let buyer_id = principal.map(|p| p.user_id);

    let inquiry_data = CreateListingInquiry {
        name: req.name,
        email: req.email,
        phone: req.phone,
        message,
        inquiry_type: Some("viewing".to_string()),
        preferred_contact: Some("phone".to_string()),
        preferred_time,
    };

    // Create through the shared handler (not the repo directly) so the
    // best-effort new-inquiry notification fires for the realtor.
    let inquiry_id = inquiry_result_to_id(
        "send viewing request",
        state
            .inquiries_handler
            .create_inquiry(listing_id, realtor_id, buyer_id, inquiry_data)
            .await,
    )?;

    tracing::info!(
        inquiry_id = %inquiry_id,
        listing_id = %listing_id,
        "Viewing request sent"
    );

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ViewingRequestResponse {
            message:
                "Your viewing request has been sent. The realtor will contact you to confirm the time."
                    .to_string(),
            inquiry_id,
        }),
    ))
}

/// List my inquiries (as a realtor or user).
#[utoipa::path(
    get,
    path = "/api/v1/inquiries",
    tag = "Inquiries",
    params(InquiryListQuery),
    responses(
        (status = 200, description = "Inquiry list", body = InquiryListResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_my_inquiries(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Query(query): Query<InquiryListQuery>,
) -> Result<Json<InquiryListResponse>, (axum::http::StatusCode, String)> {
    let page = query.page.unwrap_or(1).max(1);
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = crate::util::page_offset_i32(page, limit);

    // Run the page query and the matching COUNT in parallel — the count
    // must use the same filter as the page so clients can compute
    // `total / limit` for pagination. Returning `inquiries.len()` here
    // (the previous behaviour) silently lied on every non-final page.
    let status_filter = query.status.clone();
    let (inquiries, total) = tokio::try_join!(
        state.reality_portal_repo.get_realtor_inquiries(
            principal.user_id,
            query.status,
            limit,
            offset,
        ),
        state
            .reality_portal_repo
            .count_realtor_inquiries(principal.user_id, status_filter),
    )
    .map_err(|e| crate::util::errors::db_error("list inquiries", e))?;

    Ok(Json(InquiryListResponse {
        inquiries,
        total,
        page,
        limit,
    }))
}

/// List inquiries the authenticated buyer submitted.
///
/// Buyer-axis counterpart to [`list_my_inquiries`] (which is realtor-scoped):
/// returns only inquiries whose `user_id` matches the calling principal, so a
/// buyer sees the inquiries they sent and never another buyer's. `total` is the
/// FULL filtered count (not the current page length) so clients can paginate —
/// the page-length-as-total bug fixed for the realtor axis in PR #919.
#[utoipa::path(
    get,
    path = "/api/v1/inquiries/mine",
    tag = "Inquiries",
    params(InquiryListQuery),
    responses(
        (status = 200, description = "Buyer's inquiry list", body = InquiryListResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_buyer_inquiries(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Query(query): Query<InquiryListQuery>,
) -> Result<Json<InquiryListResponse>, (axum::http::StatusCode, String)> {
    let page = query.page.unwrap_or(1).max(1);
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = crate::util::page_offset_i32(page, limit);

    // Page query and matching COUNT run in parallel; both use the same filter
    // so `total / limit` paginates correctly.
    let status_filter = query.status.clone();
    let (inquiries, total) = tokio::try_join!(
        state.reality_portal_repo.get_buyer_inquiries(
            principal.user_id,
            query.status,
            limit,
            offset,
        ),
        state
            .reality_portal_repo
            .count_buyer_inquiries(principal.user_id, status_filter),
    )
    .map_err(|e| crate::util::errors::db_error("list buyer inquiries", e))?;

    Ok(Json(InquiryListResponse {
        inquiries,
        total,
        page,
        limit,
    }))
}

/// Get inquiry details.
#[utoipa::path(
    get,
    path = "/api/v1/inquiries/{id}",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    responses(
        (status = 200, description = "Inquiry details", body = InquiryDetailResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn get_inquiry(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<InquiryDetailResponse>, (axum::http::StatusCode, String)> {
    // Single-row lookup scoped to the calling realtor. The previous code
    // fetched the first 100 inquiries and linear-scanned in Rust, which
    // silently 404'd for any inquiry beyond the first page for power users.
    let inquiry = state
        .reality_portal_repo
        .get_inquiry_for_realtor(id, principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get inquiry", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Inquiry not found".to_string(),
            )
        })?;

    // Mark as read if not already (ownership already verified above). The
    // write's Result is routed through `mark_read_on_view_result` rather than
    // discarded, so a DB failure surfaces instead of being silently swallowed.
    // `inquiry_id` / `user_id` are threaded in so the error path can emit a
    // structured `tracing::warn!` analytics can count against (issue #4288).
    mark_read_on_view_result(
        state
            .reality_portal_repo
            .mark_inquiry_read_for_realtor(id, principal.user_id)
            .await,
        id,
        principal.user_id,
    )?;

    // Load the persisted conversation thread. Ownership is already verified by
    // the `get_inquiry_for_realtor` lookup above, so scoping by inquiry id is
    // safe here.
    let messages = state
        .reality_portal_repo
        .list_inquiry_messages(id)
        .await
        .map_err(|e| crate::util::errors::db_error("list inquiry messages", e))?
        .into_iter()
        .map(|m| InquiryMessageResponse {
            id: m.id,
            sender_type: m.sender_type,
            message: m.message,
            created_at: m.created_at.to_rfc3339(),
        })
        .collect();

    Ok(Json(InquiryDetailResponse { inquiry, messages }))
}

/// Decide what the `get_inquiry` detail handler does with the result of the
/// best-effort "mark read on view" DB write.
///
/// Viewing an inquiry flips it to `read` as a side effect. This write's
/// `Result` used to be discarded with `let _ = …await;`, so a DB failure
/// mid-write was silently swallowed: the client got `200 OK` with a body that
/// implied success while read-state had not actually changed, and ops had no
/// log line. This helper routes a failure through
/// [`crate::util::errors::db_error`] (logged server-side, generic 500 to the
/// client) exactly like every other DB call in the handler.
///
/// The matched/`bool` outcome itself is intentionally ignored: ownership is
/// already verified by the preceding `get_inquiry_for_realtor` lookup, so an
/// `Ok(false)` (row already read / no-op update) is success here, not a 404.
///
/// On the error path it emits a structured `tracing::warn!` carrying
/// `inquiry_id` and `user_id` (issue #4288) so analytics can count the
/// mark-read-on-view write-failure baseline. The full `sqlx::Error` is logged
/// server-side via the warn; only the generic `(500, "Internal server error")`
/// tuple reaches the internet-facing client — the same no-leak contract
/// [`crate::util::errors::db_error`] enforces. Client-facing behaviour is
/// unchanged (still a generic 500); only the server-side log line gains the two
/// structured fields and moves to `warn` level.
fn mark_read_on_view_result(
    outcome: Result<bool, sqlx::Error>,
    inquiry_id: Uuid,
    user_id: Uuid,
) -> Result<(), (axum::http::StatusCode, String)> {
    match outcome {
        Ok(_matched) => Ok(()),
        Err(e) => {
            tracing::warn!(
                inquiry_id = %inquiry_id,
                user_id = %user_id,
                error = ?e,
                "mark-read-on-view write failed; read-state unchanged"
            );
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error".to_string(),
            ))
        }
    }
}

/// Mark inquiry as read.
#[utoipa::path(
    put,
    path = "/api/v1/inquiries/{id}/read",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    responses(
        (status = 204, description = "Marked as read"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn mark_as_read(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    let owned = state
        .reality_portal_repo
        .mark_inquiry_read_for_realtor(id, principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("mark inquiry read", e))?;

    if owned {
        Ok(axum::http::StatusCode::NO_CONTENT)
    } else {
        Err((
            axum::http::StatusCode::NOT_FOUND,
            "Inquiry not found".to_string(),
        ))
    }
}

/// Respond to an inquiry.
#[utoipa::path(
    post,
    path = "/api/v1/inquiries/{id}/respond",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    request_body = SendInquiryMessage,
    responses(
        (status = 200, description = "Response sent", body = InquiryMessageResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn respond_to_inquiry(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<SendInquiryMessage>,
) -> Result<Json<InquiryMessageResponse>, (axum::http::StatusCode, String)> {
    // Validate message (shared guard — mirrored by the realtors respond path).
    validate_inquiry_message(&req.message)?;

    let message = state
        .reality_portal_repo
        .respond_to_inquiry(id, principal.user_id, &req.message)
        .await
        .map_err(|e| crate::util::errors::db_error("respond to inquiry", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Inquiry not found".to_string(),
            )
        })?;

    // Best-effort: email the inquirer that an answer is waiting.
    state.inquiries_handler.notify_response(id).await;

    Ok(Json(InquiryMessageResponse {
        id: message.id,
        sender_type: message.sender_type,
        message: message.message,
        created_at: message.created_at.to_rfc3339(),
    }))
}

/// Schedule a confirmed viewing for one of the realtor's own inquiries.
///
/// Realtor-scoped (the `PortalPrincipal` is the owning realtor). The handler
/// delegates to [`InquiriesHandler::schedule_viewing`], which creates the
/// `viewing_schedules` row only when the inquiry belongs to the caller
/// (`Ok(None)` → 404) and then fires the best-effort viewing reminder.
#[utoipa::path(
    post,
    path = "/api/v1/inquiries/{id}/schedule-viewing",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    request_body = ScheduleViewing,
    responses(
        (status = 201, description = "Viewing scheduled", body = ViewingSchedule),
        (status = 400, description = "Invalid schedule"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn schedule_viewing(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<ScheduleViewing>,
) -> Result<(axum::http::StatusCode, Json<ViewingSchedule>), (axum::http::StatusCode, String)> {
    // A viewing can only be scheduled for a future time.
    if req.scheduled_at <= Utc::now() {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "scheduled_at must be in the future".to_string(),
        ));
    }
    // Guard the optional duration (DB default is 30); reject non-positive or
    // absurd values before they reach the INSERT.
    if let Some(duration) = req.duration_minutes {
        if !(1..=480).contains(&duration) {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                "duration_minutes must be between 1 and 480".to_string(),
            ));
        }
    }

    let viewing = state
        .inquiries_handler
        .schedule_viewing(id, principal.user_id, req)
        .await
        .map_err(|e| crate::util::errors::db_error("schedule viewing", e))?
        .ok_or_else(inquiry_not_found)?;

    Ok((axum::http::StatusCode::CREATED, Json(viewing)))
}

fn message_response(m: db::models::InquiryMessage) -> InquiryMessageResponse {
    InquiryMessageResponse {
        id: m.id,
        sender_type: m.sender_type,
        message: m.message,
        created_at: m.created_at.to_rfc3339(),
    }
}

fn inquiry_not_found() -> (axum::http::StatusCode, String) {
    (
        axum::http::StatusCode::NOT_FOUND,
        "Inquiry not found".to_string(),
    )
}

/// Get one of the caller's own submitted inquiries with its message thread.
#[utoipa::path(
    get,
    path = "/api/v1/inquiries/mine/{id}",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    responses(
        (status = 200, description = "Inquiry details", body = InquiryDetailResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn get_buyer_inquiry(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<InquiryDetailResponse>, (axum::http::StatusCode, String)> {
    let inquiry = state
        .reality_portal_repo
        .get_inquiry_for_buyer(id, principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get buyer inquiry", e))?
        .ok_or_else(inquiry_not_found)?;

    // Ownership verified above, so scoping the thread by inquiry id is safe.
    let messages = state
        .reality_portal_repo
        .list_inquiry_messages(id)
        .await
        .map_err(|e| crate::util::errors::db_error("list inquiry messages", e))?
        .into_iter()
        .map(message_response)
        .collect();

    Ok(Json(InquiryDetailResponse { inquiry, messages }))
}

/// Send a follow-up message on one of the caller's own inquiries.
#[utoipa::path(
    post,
    path = "/api/v1/inquiries/mine/{id}/messages",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    request_body = SendInquiryMessage,
    responses(
        (status = 201, description = "Message sent", body = InquiryMessageResponse),
        (status = 400, description = "Invalid message"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found or closed")
    )
)]
pub async fn buyer_reply(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<SendInquiryMessage>,
) -> Result<(axum::http::StatusCode, Json<InquiryMessageResponse>), (axum::http::StatusCode, String)>
{
    validate_inquiry_message(&req.message)?;

    let message = state
        .reality_portal_repo
        .buyer_reply_to_inquiry(id, principal.user_id, &req.message)
        .await
        .map_err(|e| crate::util::errors::db_error("buyer reply to inquiry", e))?
        .ok_or_else(inquiry_not_found)?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(message_response(message)),
    ))
}

/// Cancel one of the caller's own viewing requests.
#[utoipa::path(
    post,
    path = "/api/v1/inquiries/mine/{id}/cancel",
    tag = "Inquiries",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    responses(
        (status = 204, description = "Viewing cancelled"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Viewing request not found")
    )
)]
pub async fn cancel_buyer_viewing(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    let cancelled = state
        .reality_portal_repo
        .cancel_viewing_for_buyer(id, principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("cancel viewing", e))?;
    if cancelled {
        Ok(axum::http::StatusCode::NO_CONTENT)
    } else {
        Err(inquiry_not_found())
    }
}

#[cfg(test)]
mod inquiry_result_mapping_tests {
    //! Regression guard for the notify-route wiring: both anonymous inquiry
    //! POSTs now create through `InquiriesHandler` (which fires the realtor
    //! notification) and translate its `InquiryResult` via
    //! [`inquiry_result_to_id`]. These tests pin that translation without a DB.
    use super::inquiry_result_to_id;
    use crate::handlers::inquiries::{
        inquiry_status, inquiry_types, preferred_contact, InquiryResult, ValidationError,
    };
    use axum::http::StatusCode;
    use chrono::Utc;
    use db::models::ListingInquiry;
    use uuid::Uuid;

    fn sample_inquiry(id: Uuid) -> ListingInquiry {
        ListingInquiry {
            id,
            listing_id: Uuid::new_v4(),
            realtor_id: Uuid::new_v4(),
            user_id: None,
            name: "Jane Buyer".to_string(),
            email: "jane@example.com".to_string(),
            phone: None,
            message: "Is this still available?".to_string(),
            inquiry_type: inquiry_types::INFO.to_string(),
            preferred_contact: preferred_contact::EMAIL.to_string(),
            preferred_time: None,
            status: inquiry_status::NEW.to_string(),
            read_at: None,
            responded_at: None,
            source: None,
            utm_source: None,
            utm_medium: None,
            created_at: Utc::now(),
        }
    }

    /// A created inquiry surfaces its id to the caller (the success path that
    /// now runs through the handler + notifier instead of the repo directly).
    #[test]
    fn created_yields_inquiry_id() {
        let id = Uuid::new_v4();
        let got = inquiry_result_to_id("ctx", InquiryResult::Created(Box::new(sample_inquiry(id))));
        assert_eq!(got.expect("created must return the inquiry id"), id);
    }

    /// A vanished listing/realtor (FK failure inside the handler) becomes a 404,
    /// preserving the pre-wiring public contract.
    #[test]
    fn listing_or_realtor_not_found_maps_to_404() {
        for result in [
            InquiryResult::ListingNotFound,
            InquiryResult::RealtorNotFound,
        ] {
            let err = inquiry_result_to_id("ctx", result).expect_err("must be an error");
            assert_eq!(err.0, StatusCode::NOT_FOUND);
            assert_eq!(err.1, "Listing not found");
        }
    }

    /// Validation errors from the handler are joined into a 400 body.
    #[test]
    fn validation_failed_maps_to_400_with_messages() {
        let result = InquiryResult::ValidationFailed(vec![
            ValidationError {
                field: "email".to_string(),
                message: "Invalid email format".to_string(),
            },
            ValidationError {
                field: "message".to_string(),
                message: "Message is required".to_string(),
            },
        ]);
        let err = inquiry_result_to_id("ctx", result).expect_err("must be an error");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert_eq!(err.1, "Invalid email format, Message is required");
    }

    /// Defensive mapping: a `RateLimited` result (unreachable today) is a 429,
    /// never a panic.
    #[test]
    fn rate_limited_maps_to_429() {
        let err = inquiry_result_to_id("ctx", InquiryResult::RateLimited).expect_err("error");
        assert_eq!(err.0, StatusCode::TOO_MANY_REQUESTS);
    }

    /// Database errors are hidden behind a generic 500 (never leaked to clients).
    #[test]
    fn database_error_maps_to_500_generic() {
        let err = inquiry_result_to_id(
            "ctx",
            InquiryResult::DatabaseError("relation \"listings\" does not exist".to_string()),
        )
        .expect_err("must be an error");
        assert_eq!(err.0, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(err.1, "Internal server error");
    }
}

#[cfg(test)]
mod mark_read_on_view_tests {
    //! Regression guard: the "mark read on view" side effect in `get_inquiry`
    //! must NOT swallow a DB failure. Before the fix the write's `Result` was
    //! discarded with `let _ = …await;`, so a transient DB error left the
    //! client with a `200 OK` that implied read-state had changed when it had
    //! not — and produced no server-side signal. These tests pin the mapping
    //! without a DB, so they run on the no-DB verify gate.
    use super::mark_read_on_view_result;
    use axum::http::StatusCode;
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
    use uuid::Uuid;

    /// A DB failure while marking read-on-view must surface as a logged generic
    /// 500 — never be swallowed into a success. This is the regression the
    /// finding was about; it fails against the pre-fix `let _ = …` behavior.
    #[test]
    fn db_error_surfaces_as_500_not_swallowed() {
        let err =
            mark_read_on_view_result(Err(sqlx::Error::PoolClosed), Uuid::new_v4(), Uuid::new_v4())
                .expect_err("a DB failure marking read-on-view must surface, not be swallowed");
        assert_eq!(err.0, StatusCode::INTERNAL_SERVER_ERROR);
        // Security contract: the generic body must not leak driver detail.
        assert_eq!(err.1, "Internal server error");
    }

    /// Both a freshly-flipped row (`Ok(true)`) and a no-op update (`Ok(false)`,
    /// already read / nothing changed) are success for the detail view:
    /// ownership is verified upstream, so an unmatched row is not a 404 here.
    #[test]
    fn ok_outcomes_are_success_regardless_of_matched_flag() {
        assert!(mark_read_on_view_result(Ok(true), Uuid::new_v4(), Uuid::new_v4()).is_ok());
        assert!(mark_read_on_view_result(Ok(false), Uuid::new_v4(), Uuid::new_v4()).is_ok());
    }

    /// A captured `tracing` event: its level, the names of the fields it carried,
    /// and its rendered `message`. Field names are collected by overriding only
    /// `record_debug` — every other `Visit::record_*` method forwards to it by
    /// default, so this catches `%`/`?`/str/int-typed fields alike.
    #[derive(Default)]
    struct Captured {
        level: Option<tracing::Level>,
        fields: Vec<String>,
        message: String,
    }

    struct FieldVisitor<'a>(&'a mut Captured);
    impl Visit for FieldVisitor<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0.message = format!("{value:?}");
            }
            self.0.fields.push(field.name().to_string());
        }
    }

    struct CaptureLayer(Arc<Mutex<Vec<Captured>>>);
    impl<S: tracing::Subscriber> Layer<S> for CaptureLayer {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
            let mut c = Captured {
                level: Some(*event.metadata().level()),
                ..Captured::default()
            };
            event.record(&mut FieldVisitor(&mut c));
            self.0.lock().unwrap().push(c);
        }
    }

    /// Issue #4288: the mark-read-on-view error path must emit a structured
    /// `tracing::warn!` carrying both `inquiry_id` and `user_id` so analytics
    /// can count the swallowed-write baseline. This fails against the pre-fix
    /// code, which logged via `db_error` at `error` level without either field.
    #[test]
    fn error_path_emits_warn_with_inquiry_id_and_user_id() {
        let events = Arc::new(Mutex::new(Vec::<Captured>::new()));
        let subscriber = tracing_subscriber::registry().with(CaptureLayer(events.clone()));

        tracing::subscriber::with_default(subscriber, || {
            let _ = mark_read_on_view_result(
                Err(sqlx::Error::PoolClosed),
                Uuid::new_v4(),
                Uuid::new_v4(),
            );
        });

        let events = events.lock().unwrap();
        let warn = events
            .iter()
            .find(|e| e.level == Some(tracing::Level::WARN))
            .expect("mark-read-on-view error path must emit a WARN event");
        assert!(
            warn.fields.iter().any(|f| f == "inquiry_id"),
            "warn must carry an `inquiry_id` field; got {:?}",
            warn.fields
        );
        assert!(
            warn.fields.iter().any(|f| f == "user_id"),
            "warn must carry a `user_id` field; got {:?}",
            warn.fields
        );
    }

    /// The success path must NOT log a warning — the structured warn is strictly
    /// an error-path signal, so it cannot inflate the analytics baseline on
    /// healthy views.
    #[test]
    fn ok_path_emits_no_warning() {
        let events = Arc::new(Mutex::new(Vec::<Captured>::new()));
        let subscriber = tracing_subscriber::registry().with(CaptureLayer(events.clone()));

        tracing::subscriber::with_default(subscriber, || {
            let _ = mark_read_on_view_result(Ok(true), Uuid::new_v4(), Uuid::new_v4());
            let _ = mark_read_on_view_result(Ok(false), Uuid::new_v4(), Uuid::new_v4());
        });

        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .all(|e| e.level != Some(tracing::Level::WARN)),
            "success path must not emit a WARN event"
        );
    }
}

#[cfg(test)]
mod length_validation_tests {
    //! Length caps are enforced by Unicode scalar count, not UTF-8 byte length.
    //! Slovak/Czech/German accented input (multi-byte chars) must not be
    //! rejected below the advertised character limit — the error strings say
    //! "characters", so the measurement has to match.
    use super::{validate_inquiry_lengths, MAX_INQUIRY_MESSAGE_LEN, MAX_INQUIRY_NAME_LEN};

    /// A name of exactly MAX_INQUIRY_NAME_LEN accented chars (2 bytes each, so
    /// well over the byte cap) is accepted. Under the old `.len()` byte check
    /// this over-rejected valid sk/cs/de names.
    #[test]
    fn accented_name_at_char_limit_is_accepted() {
        let name: String = "á".repeat(MAX_INQUIRY_NAME_LEN);
        assert!(
            name.len() > MAX_INQUIRY_NAME_LEN,
            "precondition: byte len exceeds char cap"
        );
        assert!(validate_inquiry_lengths(
            &name,
            "buyer@example.sk",
            None,
            "Dobrý deň, mám záujem."
        )
        .is_ok());
    }

    /// One accented char over the limit is still rejected — the cap is a real
    /// cap, measured in characters.
    #[test]
    fn accented_name_over_char_limit_is_rejected() {
        let name: String = "á".repeat(MAX_INQUIRY_NAME_LEN + 1);
        assert_eq!(
            validate_inquiry_lengths(&name, "buyer@example.sk", None, "hello there").unwrap_err(),
            "Name is too long"
        );
    }

    /// A full accented message at the character limit is accepted despite its
    /// byte length being roughly double.
    #[test]
    fn accented_message_at_char_limit_is_accepted() {
        let message: String = "ř".repeat(MAX_INQUIRY_MESSAGE_LEN);
        assert!(message.len() > MAX_INQUIRY_MESSAGE_LEN);
        assert!(validate_inquiry_lengths("Žofia", "z@example.cz", None, &message).is_ok());
    }
}

#[cfg(test)]
mod client_key_tests {
    use super::client_ip_bucket;
    use axum::http::HeaderMap;
    use uuid::Uuid;

    fn xff(value: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", value.parse().unwrap());
        h
    }

    fn unknown_bucket() -> Uuid {
        // The key an empty/absent/underlength header collapses to.
        client_ip_bucket(&HeaderMap::new(), 1)
    }

    /// With one trusted proxy, the client key comes from the RIGHTMOST hop
    /// (the one our proxy appended), NOT the attacker-supplied leftmost hop.
    #[test]
    fn single_proxy_uses_rightmost_hop() {
        // Attacker sends "1.2.3.4"; our proxy appends the real client 9.9.9.9.
        let spoofed = client_ip_bucket(&xff("1.2.3.4, 9.9.9.9"), 1);
        // Same real client, no spoof — must land in the SAME bucket.
        let honest = client_ip_bucket(&xff("9.9.9.9"), 1);
        assert_eq!(
            spoofed, honest,
            "rightmost (trusted) hop must drive the key; injected left hops are ignored"
        );
    }

    /// An attacker cannot mint unlimited distinct buckets by varying the
    /// leftmost hop: the key is stable as long as the real (rightmost) client
    /// is the same.
    #[test]
    fn spoofed_left_hops_do_not_change_bucket() {
        let a = client_ip_bucket(&xff("1.1.1.1, 9.9.9.9"), 1);
        let b = client_ip_bucket(&xff("2.2.2.2, 9.9.9.9"), 1);
        let c = client_ip_bucket(&xff("aaaa, bbbb, cccc, 9.9.9.9"), 1);
        assert_eq!(a, b);
        assert_eq!(a, c);
    }

    /// Distinct real clients still land in distinct buckets (throttle is
    /// per-client, not global).
    #[test]
    fn distinct_real_clients_differ() {
        let x = client_ip_bucket(&xff("9.9.9.9"), 1);
        let y = client_ip_bucket(&xff("8.8.8.8"), 1);
        assert_ne!(x, y);
    }

    /// Two trusted proxies: the real client is the second-from-right hop.
    #[test]
    fn two_proxies_count_from_the_right() {
        // client=9.9.9.9, proxyA peer appended, proxyB peer appended.
        let key = client_ip_bucket(&xff("spoof, 9.9.9.9, 10.0.0.1"), 2);
        let honest = client_ip_bucket(&xff("9.9.9.9, 10.0.0.1"), 2);
        assert_eq!(key, honest);
    }

    /// Fail-safe: a header with FEWER hops than the trusted chain implies a
    /// topology mismatch (bypassed proxy / spoof) — collapse to the shared
    /// "unknown" bucket rather than trusting an attacker value.
    #[test]
    fn underlength_header_fails_safe_to_shared_bucket() {
        // trusted_hops=2 but only one hop present.
        assert_eq!(client_ip_bucket(&xff("1.2.3.4"), 2), unknown_bucket());
    }

    /// Absent / empty header ⇒ shared bucket (never fail-open).
    #[test]
    fn missing_header_uses_shared_bucket() {
        assert_eq!(client_ip_bucket(&HeaderMap::new(), 1), unknown_bucket());
        assert_eq!(client_ip_bucket(&xff("   ,  "), 1), unknown_bucket());
    }
}

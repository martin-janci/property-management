//! Realtor routes (Epic 33: Realtor Tools).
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
use db::models::{
    CreateRealtorProfile, InquiryMessage, ListingInquiry, RealtorProfile, SendInquiryMessage,
    UpdateRealtorProfile,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Create realtors router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/profile", get(get_my_profile))
        .route("/profile", post(create_profile))
        .route("/profile", put(update_profile))
        .route("/{user_id}/profile", get(get_profile))
        .route("/inquiries", get(list_inquiries))
        .route("/inquiries/{id}/read", post(mark_inquiry_read))
        .route("/inquiries/{id}/respond", post(respond_to_inquiry))
}

/// Realtor profile response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ProfileResponse {
    pub profile: RealtorProfile,
}

/// Inquiries list response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InquiriesResponse {
    pub inquiries: Vec<ListingInquiry>,
    pub total: i64,
}

/// Inquiries query parameters.
#[derive(Debug, Deserialize, IntoParams, ToSchema)]
pub struct InquiriesQuery {
    pub status: Option<String>,
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}

/// Get current user's realtor profile.
#[utoipa::path(
    get,
    path = "/api/v1/realtors/profile",
    tag = "Realtors",
    responses(
        (status = 200, description = "Realtor profile", body = ProfileResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Profile not found")
    )
)]
pub async fn get_my_profile(
    State(state): State<AppState>,
    principal: PortalPrincipal,
) -> Result<Json<ProfileResponse>, (axum::http::StatusCode, String)> {
    let profile = state
        .reality_portal_repo
        .get_realtor_profile(principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get realtor profile", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Profile not found".to_string(),
            )
        })?;

    Ok(Json(ProfileResponse { profile }))
}

/// Get realtor profile by user ID.
#[utoipa::path(
    get,
    path = "/api/v1/realtors/{user_id}/profile",
    tag = "Realtors",
    params(("user_id" = Uuid, Path, description = "User ID")),
    responses(
        (status = 200, description = "Realtor profile", body = ProfileResponse),
        (status = 404, description = "Profile not found")
    )
)]
pub async fn get_profile(
    State(state): State<AppState>,
    Path(user_id): Path<Uuid>,
) -> Result<Json<ProfileResponse>, (axum::http::StatusCode, String)> {
    let profile = state
        .reality_portal_repo
        .get_realtor_profile(user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("get realtor profile", e))?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                "Profile not found".to_string(),
            )
        })?;

    Ok(Json(ProfileResponse {
        profile: redact_private_contact(profile),
    }))
}

/// Strip the contact details a realtor chose to hide from the PUBLIC profile.
///
/// SECURITY: this endpoint is unauthenticated. `show_phone` / `show_email` were
/// only honoured by the web UI — the API still returned the phone, WhatsApp
/// number and e-mail, so anyone could read them with a plain GET. The owner's
/// own `GET /realtors/profile` is unaffected.
fn redact_private_contact(mut profile: RealtorProfile) -> RealtorProfile {
    if !profile.show_phone {
        profile.phone = None;
        profile.whatsapp = None;
    }
    if !profile.show_email {
        profile.email_public = None;
    }
    profile
}

/// Create realtor profile.
#[utoipa::path(
    post,
    path = "/api/v1/realtors/profile",
    tag = "Realtors",
    request_body = CreateRealtorProfile,
    responses(
        (status = 201, description = "Profile created", body = ProfileResponse),
        (status = 401, description = "Unauthorized"),
        (status = 400, description = "Invalid request")
    )
)]
pub async fn create_profile(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Json(data): Json<CreateRealtorProfile>,
) -> Result<(axum::http::StatusCode, Json<ProfileResponse>), (axum::http::StatusCode, String)> {
    let profile = state
        .reality_portal_repo
        .upsert_realtor_profile(principal.user_id, data)
        .await
        .map_err(|e| {
            // A unique-constraint violation (e.g. duplicate license number)
            // means the profile conflicts with an existing one. Classify by the
            // typed SQLSTATE (23505), not the message text.
            crate::util::errors::db_error_or(
                &e,
                "create realtor profile",
                crate::util::errors::DbErrorClass::UniqueViolation,
                axum::http::StatusCode::BAD_REQUEST,
                "Profile already exists",
            )
        })?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(ProfileResponse { profile }),
    ))
}

/// Update realtor profile.
#[utoipa::path(
    put,
    path = "/api/v1/realtors/profile",
    tag = "Realtors",
    request_body = UpdateRealtorProfile,
    responses(
        (status = 200, description = "Profile updated", body = ProfileResponse),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Profile not found")
    )
)]
pub async fn update_profile(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Json(data): Json<UpdateRealtorProfile>,
) -> Result<Json<ProfileResponse>, (axum::http::StatusCode, String)> {
    // These URLs are rendered into `<img src>` / `<a href>` on the public
    // realtor page; reject `javascript:`, `data:` and any non-http(s) scheme
    // (same guard as agency branding and the user avatar).
    use crate::util::url::check_optional_image_or_link_url_field as check_url;
    check_url(&data.photo_url, "photo_url")?;
    check_url(&data.linkedin_url, "linkedin_url")?;
    check_url(&data.facebook_url, "facebook_url")?;
    check_url(&data.instagram_url, "instagram_url")?;

    let profile = state
        .reality_portal_repo
        .update_realtor_profile(principal.user_id, data)
        .await
        .map_err(|e| {
            // `fetch_one` on the UPDATE yields `RowNotFound` when the caller has
            // no profile yet. Classify by the sqlx variant, not message text —
            // the old `contains("not found")` never matched `RowNotFound`'s
            // "no rows returned …" text, so this path silently 500'd.
            crate::util::errors::db_error_or(
                &e,
                "update realtor profile",
                crate::util::errors::DbErrorClass::NotFound,
                axum::http::StatusCode::NOT_FOUND,
                "Profile not found",
            )
        })?;

    Ok(Json(ProfileResponse { profile }))
}

/// List realtor's inquiries.
#[utoipa::path(
    get,
    path = "/api/v1/realtors/inquiries",
    tag = "Realtors",
    params(InquiriesQuery),
    responses(
        (status = 200, description = "List of inquiries", body = InquiriesResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_inquiries(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Query(query): Query<InquiriesQuery>,
) -> Result<Json<InquiriesResponse>, (axum::http::StatusCode, String)> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = crate::util::clamp_offset_i32(query.offset);

    // Run the page query and the matching COUNT in parallel — the count must
    // use the same status filter as the page so clients can compute
    // `total / limit` for pagination. Returning `inquiries.len()` here (the
    // previous behaviour, #774 item 3) silently lied on every non-final page:
    // it reported the page size, not the real total.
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
    .map_err(|e| crate::util::errors::db_error("list realtor inquiries", e))?;

    Ok(Json(InquiriesResponse { inquiries, total }))
}

/// Mark inquiry as read.
#[utoipa::path(
    post,
    path = "/api/v1/realtors/inquiries/{id}/read",
    tag = "Realtors",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    responses(
        (status = 204, description = "Marked as read"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn mark_inquiry_read(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    // Issue #519 — was IDOR-able. Scoped to the calling realtor so realtor B
    // cannot flip realtor A's inquiries to 'read' (information manipulation).
    let updated = state
        .reality_portal_repo
        .mark_inquiry_read_for_realtor(id, principal.user_id)
        .await
        .map_err(|e| crate::util::errors::db_error("mark inquiry read", e))?;

    if !updated {
        return Err((
            axum::http::StatusCode::NOT_FOUND,
            "Inquiry not found".to_string(),
        ));
    }

    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Respond to inquiry.
#[utoipa::path(
    post,
    path = "/api/v1/realtors/inquiries/{id}/respond",
    tag = "Realtors",
    params(("id" = Uuid, Path, description = "Inquiry ID")),
    request_body = SendInquiryMessage,
    responses(
        (status = 201, description = "Response sent", body = InquiryMessage),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Inquiry not found")
    )
)]
pub async fn respond_to_inquiry(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Path(id): Path<Uuid>,
    Json(data): Json<SendInquiryMessage>,
) -> Result<(axum::http::StatusCode, Json<InquiryMessage>), (axum::http::StatusCode, String)> {
    // Reject empty-after-trim / over-long bodies before touching the repo,
    // mirroring the sibling POST /api/v1/inquiries/{id}/respond guard via the
    // shared helper so the two paths cannot drift.
    crate::routes::inquiries::validate_inquiry_message(&data.message)?;

    let message = state
        .reality_portal_repo
        .respond_to_inquiry(id, principal.user_id, &data.message)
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

    Ok((axum::http::StatusCode::CREATED, Json(message)))
}

#[cfg(test)]
mod public_profile_redaction_tests {
    use super::redact_private_contact;
    use db::models::RealtorProfile;

    fn profile(show_phone: bool, show_email: bool) -> RealtorProfile {
        serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::nil(),
            "user_id": uuid::Uuid::nil(),
            "photo_url": null, "bio": null, "tagline": null,
            "specializations": null, "experience_years": null, "languages": null,
            "license_number": null, "license_verified_at": null, "certifications": null,
            "phone": "+421900000000", "whatsapp": "+421900000001",
            "email_public": "agent@example.com",
            "linkedin_url": null, "facebook_url": null, "instagram_url": null,
            "show_phone": show_phone, "show_email": show_email, "accept_inquiries": true,
            "total_listings": 0, "active_listings": 0, "total_views": 0,
            "total_inquiries": 0, "avg_response_time_hours": null,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        }))
        .expect("valid profile fixture")
    }

    #[test]
    fn hidden_contact_details_are_stripped() {
        let redacted = redact_private_contact(profile(false, false));
        assert!(redacted.phone.is_none());
        assert!(redacted.whatsapp.is_none());
        assert!(redacted.email_public.is_none());
    }

    #[test]
    fn visible_contact_details_are_kept() {
        let kept = redact_private_contact(profile(true, true));
        assert_eq!(kept.phone.as_deref(), Some("+421900000000"));
        assert_eq!(kept.email_public.as_deref(), Some("agent@example.com"));
    }
}

#[cfg(test)]
mod respond_validation_tests {
    //! Guard for POST /api/v1/realtors/inquiries/{id}/respond. The handler runs
    //! the shared [`validate_inquiry_message`] check before the repo call, so
    //! empty-after-trim and over-long bodies are rejected with 400 (no DB
    //! needed — the length/emptiness rule is a pure function). This mirrors the
    //! sibling /api/v1/inquiries/{id}/respond guard so the two cannot drift.
    use crate::routes::inquiries::validate_inquiry_message;
    use axum::http::StatusCode;

    #[test]
    fn empty_message_is_rejected_with_400() {
        let err =
            validate_inquiry_message("   ").expect_err("whitespace-only body must be rejected");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn over_long_message_is_rejected_with_400() {
        // 5001 scalar values — exactly one past MAX_INQUIRY_MESSAGE_LEN (5000).
        let body = "a".repeat(5001);
        let err = validate_inquiry_message(&body).expect_err("5001-char body must be rejected");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn valid_message_is_accepted() {
        assert!(validate_inquiry_message("Hello, I'm interested in this listing.").is_ok());
    }
}

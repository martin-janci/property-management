//! Portal webhook routes (Epic 105: Portal Syndication).
//!
//! UC-32.9: Handle Portal Webhooks
//!
//! Story 105.4: Portal Webhook Receivers
//! (delivers the portal-webhook scope of Story 83.3: Real Estate Portal
//! Webhooks — these receivers are the single implementation of both story
//! ids; the parser/connection helpers live in `integrations::portals`.)
//! - Receive webhooks from external real estate portals
//! - Handle view counts, inquiries, and status updates
//! - HMAC signature verification for webhook security

use crate::state::AppState;
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use chrono::Utc;
use common::errors::ErrorResponse;
use db::models::{
    listing_portal, webhook_event_type, PortalInquiryWebhook, PortalViewWebhook, PortalWebhookEvent,
};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use utoipa::ToSchema;

type HmacSha256 = Hmac<Sha256>;

/// Header carrying the signed unix-seconds timestamp for replay protection.
const TIMESTAMP_HEADER: &str = "X-Webhook-Timestamp";

/// Maximum accepted skew (seconds) between a per-portal webhook's signed
/// timestamp and the receiver's clock. Mirrors the connection-scoped portal
/// receiver and the Stripe receiver (both ±300s).
const PORTAL_WEBHOOK_TOLERANCE_SECS: i64 = 300;

// ============================================================================
// Router
// ============================================================================

/// Portal webhooks router for receiving events from external portals.
pub fn router() -> Router<AppState> {
    Router::new()
        // Reality Portal webhooks
        .route("/reality-portal/views", post(reality_portal_views_webhook))
        .route(
            "/reality-portal/inquiries",
            post(reality_portal_inquiry_webhook),
        )
        // SReality webhooks
        .route("/sreality/views", post(sreality_views_webhook))
        .route("/sreality/inquiries", post(sreality_inquiry_webhook))
        // Bezrealitky webhooks
        .route("/bezrealitky/views", post(bezrealitky_views_webhook))
        .route("/bezrealitky/inquiries", post(bezrealitky_inquiry_webhook))
        // Nehnutelnosti.sk webhooks
        .route("/nehnutelnosti/views", post(nehnutelnosti_views_webhook))
        .route(
            "/nehnutelnosti/inquiries",
            post(nehnutelnosti_inquiry_webhook),
        )
        // Generic webhook endpoint (portal specified in path)
        .route("/{portal}/events", post(generic_portal_webhook))
}

// ============================================================================
// Webhook Response Types
// ============================================================================

/// Webhook acknowledgment response.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct WebhookAckResponse {
    /// Whether the webhook was processed successfully
    pub success: bool,
    /// Optional message
    pub message: Option<String>,
    /// Timestamp of acknowledgment
    pub acknowledged_at: chrono::DateTime<Utc>,
}

/// Generic portal webhook event.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GenericPortalEvent {
    /// Event type
    pub event_type: String,
    /// External listing ID
    pub external_id: String,
    /// Event payload
    pub payload: serde_json::Value,
    /// Timestamp of the event
    pub timestamp: Option<chrono::DateTime<Utc>>,
}

// ============================================================================
// Signature Verification
// ============================================================================

/// Verify webhook signature using HMAC-SHA256.
fn verify_webhook_signature(
    headers: &HeaderMap,
    body: &Bytes,
    secret: &str,
    signature_header: &str,
) -> Result<(), String> {
    // Get signature from headers
    let signature = headers
        .get(signature_header)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "Missing signature header".to_string())?;

    // Decode expected signature
    let expected = BASE64
        .decode(signature.trim_start_matches("sha256="))
        .map_err(|e| format!("Invalid signature format: {}", e))?;

    // Calculate actual signature
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|e| format!("Invalid secret key: {}", e))?;
    mac.update(body);

    // Verify
    mac.verify_slice(&expected)
        .map_err(|_| "Signature verification failed".to_string())?;

    Ok(())
}

/// Get webhook secret for a portal from environment.
///
/// SECURITY (#2263): a present-but-empty env var must read as "unconfigured",
/// not as an empty signing key. Deploy tooling forwards these vars as `""`
/// when unset (compose/blue-green passthrough from #2259), and an HMAC keyed
/// with the empty string is computable by anyone — treating it as configured
/// would flip the receiver from fail-closed to forgeable.
fn get_portal_webhook_secret(portal: &str) -> Option<String> {
    let env_key = format!("{}_WEBHOOK_SECRET", portal.to_uppercase().replace('-', "_"));
    std::env::var(&env_key).ok().filter(|s| !s.is_empty())
}

/// Verify a portal webhook, failing **closed**.
///
/// Security (#833): the webhook receivers used to skip signature verification
/// whenever the `<PORTAL>_WEBHOOK_SECRET` env var was unset — accepting any
/// unverified, attacker-forged payload. This helper inverts that contract:
///
/// - If the secret is **not** configured, the webhook is **rejected** with
///   `401 WEBHOOK_NOT_CONFIGURED` and a clear error is logged. We never accept
///   an unverified webhook.
/// - If the secret **is** configured, the HMAC-SHA256 signature in
///   `signature_header` must be present and valid (constant-time compare via
///   `Mac::verify_slice`); otherwise the webhook is rejected with
///   `401 INVALID_SIGNATURE`.
fn require_portal_webhook_verification(
    portal: &str,
    headers: &HeaderMap,
    body: &Bytes,
    signature_header: &str,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let Some(secret) = get_portal_webhook_secret(portal) else {
        tracing::error!(
            portal = %portal,
            "Rejecting webhook: no {}_WEBHOOK_SECRET configured — refusing to accept unverified webhook",
            portal.to_uppercase().replace('-', "_"),
        );
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new(
                "WEBHOOK_NOT_CONFIGURED",
                "Webhook signature verification is not configured for this portal",
            )),
        ));
    };

    // Replay protection (issue #2330, gap 83-3): these per-portal receivers
    // PERSIST state (views/inquiries), so an unguarded body-only HMAC lets a
    // captured valid delivery be replayed indefinitely to inflate view counts
    // or duplicate inquiries. When the sender includes an `X-Webhook-Timestamp`,
    // enforce the same signed-timestamp freshness window as the connection-
    // scoped and Stripe receivers: the timestamp is folded into the signed
    // payload (`"{timestamp}.{body}"`) so it cannot be swapped independently of
    // the signature, and deliveries outside ±PORTAL_WEBHOOK_TOLERANCE_SECS are
    // rejected 401.
    //
    // Staged rollout (accept-both -> enforce): external portals currently sign
    // the bare body with no timestamp. Until those senders are migrated we still
    // accept a legacy body-only signature when no timestamp header is present,
    // logging a deprecation warning. Once every portal signs "{timestamp}.{body}"
    // this legacy branch should be removed so replay protection is mandatory.
    if let Some(timestamp_raw) = headers.get(TIMESTAMP_HEADER).and_then(|v| v.to_str().ok()) {
        return verify_timestamped_portal_webhook(
            portal,
            &secret,
            headers,
            body,
            signature_header,
            timestamp_raw,
            Utc::now().timestamp(),
            PORTAL_WEBHOOK_TOLERANCE_SECS,
        );
    }

    if let Err(e) = verify_webhook_signature(headers, body, &secret, signature_header) {
        tracing::warn!(portal = %portal, error = %e, "Webhook signature verification failed");
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new("INVALID_SIGNATURE", &e)),
        ));
    }

    tracing::warn!(
        portal = %portal,
        "Portal webhook accepted with a legacy body-only signature and no {TIMESTAMP_HEADER} — \
         replay protection is NOT in effect for this delivery. Migrate this sender to sign \
         \"{{timestamp}}.{{body}}\" and send {TIMESTAMP_HEADER} (issue #2330)."
    );

    Ok(())
}

/// Verify a per-portal webhook that carries an `X-Webhook-Timestamp`, enforcing
/// both authenticity **and** freshness (issue #2330).
///
/// The signature covers the signed payload `"{timestamp}.{body}"` (base64
/// HMAC-SHA256, matching the encoding the body-only per-portal scheme already
/// uses) so the timestamp cannot be swapped without invalidating the signature,
/// and the timestamp must be within `tolerance_secs` of `now_unix`. Every
/// rejection maps to an opaque `401 INVALID_SIGNATURE` so the reason is not
/// leaked to the caller (the discriminant is logged instead). `now_unix` is
/// injected so the window is unit-testable without wall-clock dependence.
#[allow(clippy::too_many_arguments)]
fn verify_timestamped_portal_webhook(
    portal: &str,
    secret: &str,
    headers: &HeaderMap,
    body: &Bytes,
    signature_header: &str,
    timestamp_raw: &str,
    now_unix: i64,
    tolerance_secs: i64,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    fn reject() -> (StatusCode, Json<ErrorResponse>) {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new(
                "INVALID_SIGNATURE",
                "Webhook signature or freshness verification failed",
            )),
        )
    }

    let Ok(timestamp) = timestamp_raw.trim().parse::<i64>() else {
        tracing::warn!(portal = %portal, "Portal webhook rejected: malformed {TIMESTAMP_HEADER}");
        return Err(reject());
    };

    // Freshness — overflow-proof shared helper (rejects adversarial i64::MIN/MAX).
    if !integrations::portals::timestamp_within_tolerance(now_unix, timestamp, tolerance_secs) {
        tracing::warn!(
            portal = %portal,
            "Portal webhook rejected: timestamp outside tolerance window (replay defense)"
        );
        return Err(reject());
    }

    let Some(signature) = headers.get(signature_header).and_then(|v| v.to_str().ok()) else {
        tracing::warn!(portal = %portal, "Portal webhook rejected: missing signature header");
        return Err(reject());
    };

    let Ok(expected) = BASE64.decode(signature.trim_start_matches("sha256=")) else {
        tracing::warn!(portal = %portal, "Portal webhook rejected: signature is not valid base64");
        return Err(reject());
    };

    // signed_payload = "{timestamp}.{raw_body}"
    let mut signed = Vec::with_capacity(body.len() + 20);
    signed.extend_from_slice(timestamp.to_string().as_bytes());
    signed.push(b'.');
    signed.extend_from_slice(body);

    let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) else {
        return Err(reject());
    };
    mac.update(&signed);
    // `verify_slice` is constant-time.
    if mac.verify_slice(&expected).is_err() {
        tracing::warn!(
            portal = %portal,
            "Portal webhook rejected: signature mismatch over \"{{timestamp}}.{{body}}\""
        );
        return Err(reject());
    }

    Ok(())
}

// ============================================================================
// Reality Portal Webhooks
// ============================================================================

/// Handle views webhook from Reality Portal.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/reality-portal/views",
    request_body = PortalViewWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn reality_portal_views_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification("reality_portal", &headers, &body, "X-Webhook-Signature")?;

    // Parse the request
    let webhook: PortalViewWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    // Process the view event
    process_view_webhook(&state, listing_portal::REALITY_PORTAL, &webhook).await
}

/// Handle inquiry webhook from Reality Portal.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/reality-portal/inquiries",
    request_body = PortalInquiryWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn reality_portal_inquiry_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification("reality_portal", &headers, &body, "X-Webhook-Signature")?;

    // Parse the request
    let webhook: PortalInquiryWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    // Process the inquiry event
    process_inquiry_webhook(&state, listing_portal::REALITY_PORTAL, &webhook).await
}

// ============================================================================
// SReality Webhooks
// ============================================================================

/// Handle views webhook from SReality.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/sreality/views",
    request_body = PortalViewWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn sreality_views_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification("sreality", &headers, &body, "X-SReality-Signature")?;

    let webhook: PortalViewWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    process_view_webhook(&state, listing_portal::SREALITY, &webhook).await
}

/// Handle inquiry webhook from SReality.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/sreality/inquiries",
    request_body = PortalInquiryWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn sreality_inquiry_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification("sreality", &headers, &body, "X-SReality-Signature")?;

    let webhook: PortalInquiryWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    process_inquiry_webhook(&state, listing_portal::SREALITY, &webhook).await
}

// ============================================================================
// Bezrealitky Webhooks
// ============================================================================

/// Handle views webhook from Bezrealitky.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/bezrealitky/views",
    request_body = PortalViewWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn bezrealitky_views_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification("bezrealitky", &headers, &body, "X-BR-Signature")?;

    let webhook: PortalViewWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    process_view_webhook(&state, listing_portal::BEZREALITKY, &webhook).await
}

/// Handle inquiry webhook from Bezrealitky.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/bezrealitky/inquiries",
    request_body = PortalInquiryWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn bezrealitky_inquiry_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification("bezrealitky", &headers, &body, "X-BR-Signature")?;

    let webhook: PortalInquiryWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    process_inquiry_webhook(&state, listing_portal::BEZREALITKY, &webhook).await
}

// ============================================================================
// Nehnutelnosti.sk Webhooks
// ============================================================================

/// Handle views webhook from Nehnutelnosti.sk.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/nehnutelnosti/views",
    request_body = PortalViewWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn nehnutelnosti_views_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification(
        "nehnutelnosti",
        &headers,
        &body,
        "X-Nehnutelnosti-Signature",
    )?;

    let webhook: PortalViewWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    process_view_webhook(&state, listing_portal::NEHNUTELNOSTI, &webhook).await
}

/// Handle inquiry webhook from Nehnutelnosti.sk.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/nehnutelnosti/inquiries",
    request_body = PortalInquiryWebhook,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
    ),
    tag = "Portal Webhooks"
)]
async fn nehnutelnosti_inquiry_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification(
        "nehnutelnosti",
        &headers,
        &body,
        "X-Nehnutelnosti-Signature",
    )?;

    let webhook: PortalInquiryWebhook = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    process_inquiry_webhook(&state, listing_portal::NEHNUTELNOSTI, &webhook).await
}

// ============================================================================
// Generic Portal Webhook
// ============================================================================

/// Handle generic webhook from any portal.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/portals/{portal}/events",
    params(("portal" = String, Path, description = "Portal name")),
    request_body = GenericPortalEvent,
    responses(
        (status = 200, description = "Webhook processed", body = WebhookAckResponse),
        (status = 401, description = "Invalid signature"),
        (status = 400, description = "Invalid request"),
        (status = 404, description = "Unknown portal"),
    ),
    tag = "Portal Webhooks"
)]
async fn generic_portal_webhook(
    State(state): State<AppState>,
    Path(portal): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Validate portal
    let valid_portals = [
        listing_portal::REALITY_PORTAL,
        listing_portal::SREALITY,
        listing_portal::BEZREALITKY,
        listing_portal::NEHNUTELNOSTI,
    ];

    if !valid_portals.contains(&portal.as_str()) {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new(
                "UNKNOWN_PORTAL",
                format!("Unknown portal: {}", portal),
            )),
        ));
    }

    // Verify signature — fails closed if no secret is configured (#833).
    require_portal_webhook_verification(&portal, &headers, &body, "X-Webhook-Signature")?;

    // Parse the generic event
    let event: GenericPortalEvent = serde_json::from_slice(&body).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_REQUEST", e.to_string())),
        )
    })?;

    // Find the syndication by external ID
    let syndication = state
        .listing_repo
        .find_syndication_by_external_id(&portal, &event.external_id)
        .await
        .map_err(|e| {
            tracing::error!(portal = %portal, error = %e, "Database error looking up syndication");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to look up syndication",
                )),
            )
        })?;

    let syndication = match syndication {
        Some(s) => s,
        None => {
            tracing::warn!(
                portal = %portal,
                external_id = %event.external_id,
                "Syndication not found for external ID"
            );
            return Ok(Json(WebhookAckResponse {
                success: false,
                message: Some("Syndication not found".to_string()),
                acknowledged_at: Utc::now(),
            }));
        }
    };

    // Record the event. Dedup per delivery (payload content), not per listing —
    // see `delivery_dedup_key`.
    let generic_dedup_key = delivery_dedup_key(&event.external_id, &event.payload);
    let _ = state
        .listing_repo
        .record_webhook_event(
            syndication.listing_id,
            syndication.id,
            &portal,
            &event.event_type,
            Some(&generic_dedup_key),
            event.payload,
        )
        .await
        .map_err(|e| {
            tracing::error!(
                portal = %portal,
                external_id = %event.external_id,
                error = %e,
                "Failed to record webhook event"
            );
        });

    tracing::info!(
        portal = %portal,
        event_type = %event.event_type,
        external_id = %event.external_id,
        listing_id = %syndication.listing_id,
        "Processed generic portal webhook"
    );

    Ok(Json(WebhookAckResponse {
        success: true,
        message: None,
        acknowledged_at: Utc::now(),
    }))
}

// ============================================================================
// Helper Functions
// ============================================================================

/// Build the per-delivery dedup key stored in `portal_webhook_events.external_id`.
///
/// The dedup index is `(portal, event_type, external_id)`. Passing the bare
/// *listing* external id there (as this module used to) keyed the dedup on the
/// listing, not on the delivery: after the first view / inquiry for a listing,
/// every later event for that same listing conflicted and was dropped as a
/// "duplicate" — i.e. the second and all following **leads** for a listing were
/// acked and silently discarded, and view counters froze after one delivery.
///
/// The key is `"<listing external id>#<sha256(event content)>"`: an honest
/// retry / replay of the same delivery reproduces the same content and still
/// dedups, while a genuinely new event (different sender / message /
/// timestamp / count) gets its own row. The listing id prefix is truncated so
/// the key always fits the `VARCHAR(255)` column.
fn delivery_dedup_key(external_id: &str, content: &serde_json::Value) -> String {
    use sha2::Digest;

    let mut hasher = Sha256::new();
    hasher.update(external_id.as_bytes());
    hasher.update([0u8]);
    hasher.update(content.to_string().as_bytes());
    let digest = hex::encode(hasher.finalize());

    let prefix: String = external_id.chars().take(180).collect();
    format!("{prefix}#{digest}")
}

/// Process a view webhook event.
async fn process_view_webhook(
    state: &AppState,
    portal: &str,
    webhook: &PortalViewWebhook,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Find the syndication by external ID
    let syndication = state
        .listing_repo
        .find_syndication_by_external_id(portal, &webhook.external_id)
        .await
        .map_err(|e| {
            tracing::error!(portal = %portal, error = %e, "Database error looking up syndication");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to look up syndication",
                )),
            )
        })?;

    let syndication = match syndication {
        Some(s) => s,
        None => {
            tracing::warn!(
                portal = %portal,
                external_id = %webhook.external_id,
                "Syndication not found for external ID"
            );
            return Ok(Json(WebhookAckResponse {
                success: false,
                message: Some("Syndication not found".to_string()),
                acknowledged_at: Utc::now(),
            }));
        }
    };

    // Record the view event, then gate the counter on a *fresh* insert.
    //
    // #2360: the counter increment must be idempotent under replay/retry. A
    // captured valid delivery replayed inside the freshness window, or an
    // honest portal's at-least-once retry, arrives with the same
    // `(portal, event_type, external_id)` and hits the partial unique index on
    // `portal_webhook_events` created by migration 00219 (#2358 — the dedup
    // anchor this gate depends on). Previously both calls were fire-and-forget
    // (`let _ = ...`), so `increment_syndication_stats` ran unconditionally and
    // every duplicate delivery re-added `views_count` into the syndication's
    // `total_views` counter (migration 00220) — the exact view-count inflation
    // PR #2354 set out to prevent. We now mirror the inquiry path's dedup:
    // advance the counter only when the event was newly recorded.
    //
    // The dedup key is per *delivery* (see `delivery_dedup_key`), not per
    // listing. A view batch that carries no event timestamp has nothing that
    // distinguishes a retry from the next batch (`{external_id, views_count: 1}`
    // repeats legitimately), so it is recorded without a dedup key rather than
    // collapsing every later batch into the first one.
    let view_content = serde_json::json!({
        "views_count": webhook.views_count,
        "timestamp": webhook.timestamp,
    });
    let view_dedup_key = webhook
        .timestamp
        .map(|_| delivery_dedup_key(&webhook.external_id, &view_content));
    let record_result = state
        .listing_repo
        .record_webhook_event(
            syndication.listing_id,
            syndication.id,
            portal,
            webhook_event_type::VIEW,
            view_dedup_key.as_deref(),
            view_content,
        )
        .await;

    match classify_webhook_persist(record_result.as_ref()) {
        WebhookPersistOutcome::Recorded => {
            // Fresh delivery — advance the syndication view counter exactly once.
            let _ = state
                .listing_repo
                .increment_syndication_stats(syndication.id, webhook.views_count, 0)
                .await;
            tracing::info!(
                portal = %portal,
                external_id = %webhook.external_id,
                listing_id = %syndication.listing_id,
                views_count = webhook.views_count,
                "Processed view webhook"
            );
        }
        WebhookPersistOutcome::Duplicate => {
            // Replay / at-least-once retry of an already-recorded delivery. Ack
            // 200 so the portal stops retrying, but do NOT re-count — this is
            // the no-view-count-inflation property (#2360).
            tracing::info!(
                portal = %portal,
                external_id = %webhook.external_id,
                listing_id = %syndication.listing_id,
                "View webhook already recorded (duplicate delivery) — skipping stat increment (#2360)"
            );
        }
        WebhookPersistOutcome::Retry => {
            // Could not persist the event. View analytics are best-effort
            // (unlike the lead-bearing inquiry path), so we still ack 200 — but
            // we must not count an event we could not confirm was recorded, or
            // we'd reintroduce inflation on a path with no idempotency anchor.
            let err = record_result.expect_err("Retry outcome implies an Err result");
            tracing::error!(
                portal = %portal,
                external_id = %webhook.external_id,
                error = %err,
                "Failed to record view event — skipping stat increment"
            );
        }
    }

    Ok(Json(WebhookAckResponse {
        success: true,
        message: None,
        acknowledged_at: Utc::now(),
    }))
}

/// Process an inquiry webhook event.
async fn process_inquiry_webhook(
    state: &AppState,
    portal: &str,
    webhook: &PortalInquiryWebhook,
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Find the syndication by external ID
    let syndication = state
        .listing_repo
        .find_syndication_by_external_id(portal, &webhook.external_id)
        .await
        .map_err(|e| {
            tracing::error!(portal = %portal, error = %e, "Database error looking up syndication");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DATABASE_ERROR",
                    "Failed to look up syndication",
                )),
            )
        })?;

    let syndication = match syndication {
        Some(s) => s,
        None => {
            // #2342 finding 2: unlike the analytics (view / generic) paths, the
            // inquiry path carries a *lead*. #2275 fixed the silent-drop only for
            // the DB-error branch; an inquiry whose syndication mapping is briefly
            // absent (e.g. racing the syndication upsert) still took a
            // `success:false` / 200 ack and was dropped with only a `warn!`, and
            // the portal never retried. Escalate to a retriable 500 so the portal
            // re-delivers the lead instead of dropping it — mirroring #2275's
            // "prefer retry over silent drop" contract for lead-bearing events.
            //
            // `event = "inquiry_syndication_unmatched"` is the stable token to
            // alert on (a log-based metric surrogate until a counter facade
            // lands — see PR notes). Trade-off: a genuinely-unknown external_id
            // will be retried by the portal; acceptable here because the sender
            // is signature-verified (#833) and only delivers inquiries for
            // listings we syndicated to it, so unmatched ⇒ transient race. A
            // bounded dead-letter table is the durable follow-up (finding 3).
            tracing::error!(
                portal = %portal,
                external_id = %webhook.external_id,
                event = "inquiry_syndication_unmatched",
                "No syndication mapping for inbound inquiry lead — returning 500 so the portal retries (#2342 finding 2)"
            );
            return inquiry_unmatched_syndication_response();
        }
    };

    // Record the inquiry event.
    //
    // UNLIKE the view / generic paths (analytics, genuinely best-effort), an
    // inquiry carries a *lead* — sender name / email / phone / message. If the
    // write fails and we still ack the portal with `success: true` / HTTP 200,
    // the lead is silently lost: the portal treats the delivery as accepted and
    // never retries, and there is no record anywhere (#2275). So on this path we
    // must propagate a genuine persistence failure to the caller as 500 so the
    // portal retries. A duplicate delivery (unique-constraint violation) is
    // instead an idempotent success — we ack 200 so retries of an
    // already-recorded lead don't 500 forever.
    // Dedup per delivery (lead content), never per listing — see
    // `delivery_dedup_key`: a second, different lead for the same listing must
    // be recorded, not acked-and-dropped as a "duplicate".
    let inquiry_content = serde_json::json!({
        "sender_name": webhook.sender_name,
        "sender_email": webhook.sender_email,
        "sender_phone": webhook.sender_phone,
        "message": webhook.message,
        "timestamp": webhook.timestamp,
    });
    let inquiry_dedup_key = delivery_dedup_key(&webhook.external_id, &inquiry_content);
    let record_result = state
        .listing_repo
        .record_webhook_event(
            syndication.listing_id,
            syndication.id,
            portal,
            webhook_event_type::INQUIRY,
            Some(&inquiry_dedup_key),
            inquiry_content,
        )
        .await;

    match classify_webhook_persist(record_result.as_ref()) {
        WebhookPersistOutcome::Recorded => {}
        WebhookPersistOutcome::Duplicate => {
            // Already recorded on an earlier delivery — ack idempotently so the
            // portal stops retrying, but do not double-count stats.
            tracing::info!(
                portal = %portal,
                external_id = %webhook.external_id,
                listing_id = %syndication.listing_id,
                "Inquiry webhook already recorded (duplicate delivery) — acking idempotently"
            );
            return Ok(Json(WebhookAckResponse {
                success: true,
                message: Some("Inquiry already recorded".to_string()),
                acknowledged_at: Utc::now(),
            }));
        }
        WebhookPersistOutcome::Retry => {
            // Genuine write failure — the lead is NOT persisted. Return 5xx so
            // the portal retries instead of silently dropping the lead (#2275).
            let err = record_result.expect_err("Retry outcome implies an Err result");
            tracing::error!(
                portal = %portal,
                external_id = %webhook.external_id,
                error = %err,
                "Failed to persist inbound inquiry lead — returning 500 so the portal retries"
            );
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "LEAD_PERSISTENCE_FAILED",
                    "Failed to persist inquiry lead; please retry",
                )),
            ));
        }
    }

    // Update stats
    let _ = state
        .listing_repo
        .increment_syndication_stats(syndication.id, 0, 1)
        .await;

    tracing::info!(
        portal = %portal,
        external_id = %webhook.external_id,
        listing_id = %syndication.listing_id,
        "Processed inquiry webhook"
    );

    Ok(Json(WebhookAckResponse {
        success: true,
        message: None,
        acknowledged_at: Utc::now(),
    }))
}

/// Classification of a `record_webhook_event` result, shared by both the
/// inquiry-lead path and the view-analytics path.
///
/// Both paths need the same insert-vs-duplicate signal — the difference is only
/// in what the caller *does* with each outcome:
/// - the inquiry path carries a lead that must not be silently dropped (#2275),
///   so a `Retry` becomes a 5xx to force re-delivery;
/// - the view path (#2360) must not double-count a replayed / retried delivery,
///   so it advances the syndication counter only on `Recorded`.
///
/// Sharing one classifier keeps the two receivers' dedup logic in lock-step so
/// the view path can't silently drift back into unconditional counting.
#[derive(Debug, PartialEq, Eq)]
enum WebhookPersistOutcome {
    /// The event was freshly written — the caller may act on it (ack the lead /
    /// advance analytics counters) exactly once.
    Recorded,
    /// A duplicate delivery of an already-recorded event (unique violation).
    /// Idempotent success — ack 200 so the portal stops retrying, and do NOT
    /// re-apply any side effect (no double lead, no inflated view count).
    Duplicate,
    /// A genuine write failure — the event is NOT persisted. The caller decides
    /// how to react: the lead-bearing inquiry path returns 5xx so the portal
    /// retries; the best-effort view path acks 200 but skips the counter.
    Retry,
}

/// Whether a SQLx error is a Postgres unique-constraint violation
/// (SQLSTATE `23505`). Used to treat a duplicate inquiry delivery as an
/// idempotent success rather than a retriable write failure.
fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(
        err,
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23505")
    )
}

/// Classify the result of persisting a portal webhook event. Shared by both the
/// inquiry-lead path and the view-analytics path (#2360).
///
/// DEDUP ANCHOR (#2360 + #2358, resolved): `record_webhook_event` now dedups via
/// `ON CONFLICT (portal, event_type, external_id) DO NOTHING` on the partial
/// unique index (migration 00219, #2358 — now landed), so a duplicate delivery
/// surfaces as `Ok(None)` (insert suppressed) rather than a raw unique violation.
/// We still map an explicit `23505` unique violation to `Duplicate` too, so the
/// classifier is correct regardless of which mechanism reports the conflict.
///
/// - `Ok(Some(_))` -> [`WebhookPersistOutcome::Recorded`] (apply side effect once)
/// - `Ok(None)` (conflict, insert suppressed) -> [`WebhookPersistOutcome::Duplicate`] (idempotent, skip side effect)
/// - unique violation -> [`WebhookPersistOutcome::Duplicate`] (idempotent, skip side effect)
/// - any other error -> [`WebhookPersistOutcome::Retry`] (persistence failed)
///
/// Both paths are covered by tests below.
fn classify_webhook_persist(
    result: Result<&Option<PortalWebhookEvent>, &sqlx::Error>,
) -> WebhookPersistOutcome {
    match result {
        Ok(Some(_)) => WebhookPersistOutcome::Recorded,
        Ok(None) => WebhookPersistOutcome::Duplicate,
        Err(e) if is_unique_violation(e) => WebhookPersistOutcome::Duplicate,
        Err(_) => WebhookPersistOutcome::Retry,
    }
}

/// Response for an inbound INQUIRY whose syndication mapping cannot be found.
///
/// The inquiry path is lead-bearing (#2342 finding 2): an unmatched syndication
/// must escalate to a retriable `500` rather than a silent `success:false` / 200
/// ack, so the portal re-delivers the lead instead of dropping it. Extracted as
/// a pure fn so the contract is unit-testable without a DB/pool (mirroring
/// `classify_webhook_persist`).
fn inquiry_unmatched_syndication_response(
) -> Result<Json<WebhookAckResponse>, (StatusCode, Json<ErrorResponse>)> {
    Err((
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse::new(
            "LEAD_SYNDICATION_UNMATCHED",
            "No syndication mapping found for inquiry; please retry",
        )),
    ))
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    //! Regression for #833: portal webhook signature verification must fail
    //! **closed**.
    //!
    //! On `main`/`dev` the receivers skipped verification entirely whenever the
    //! `<PORTAL>_WEBHOOK_SECRET` env var was unset, accepting any forged
    //! payload. These tests pin the inverted contract directly at the security
    //! gate (`require_portal_webhook_verification`), which runs before body
    //! parsing and any DB access — so no pool/AppState is needed.

    use super::*;

    // `std::env::{set_var, remove_var}` are not safe to interleave with
    // `getenv` on glibc, and the unit tests in this binary run concurrently.
    // Serialize every test that touches the env behind one mutex.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    const SIG_HEADER: &str = "X-Webhook-Signature";

    /// Compute the `sha256=<base64>` signature header value the verifier expects.
    fn sign(secret: &str, body: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body);
        format!("sha256={}", BASE64.encode(mac.finalize().into_bytes()))
    }

    fn env_key(portal: &str) -> String {
        format!("{}_WEBHOOK_SECRET", portal.to_uppercase().replace('-', "_"))
    }

    /// Regression for #2263: a present-but-EMPTY `<PORTAL>_WEBHOOK_SECRET`
    /// (what compose/blue-green passthrough injects when the operator leaves
    /// the var unset) must read as "unconfigured" and reject — even a payload
    /// carrying a signature correctly HMAC'd with the empty key, which any
    /// attacker can compute.
    #[test]
    fn rejects_empty_secret_even_with_empty_key_signature() {
        let _guard = ENV_LOCK.lock().unwrap();
        let portal = "reality_portal";
        std::env::set_var(env_key(portal), "");

        let body = Bytes::from_static(b"{\"external_id\":\"forged\"}");
        let mut headers = HeaderMap::new();
        headers.insert(SIG_HEADER, sign("", &body).parse().unwrap());

        let res = require_portal_webhook_verification(portal, &headers, &body, SIG_HEADER);
        std::env::remove_var(env_key(portal));

        let (status, _) = res.expect_err("empty secret must read as unconfigured and REJECT");
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "empty secret must fail closed with 401, not verify against the empty key"
        );
    }

    #[test]
    fn rejects_when_no_secret_configured() {
        let _guard = ENV_LOCK.lock().unwrap();
        let portal = "reality_portal";
        std::env::remove_var(env_key(portal));

        let body = Bytes::from_static(b"{\"external_id\":\"x\"}");
        let headers = HeaderMap::new();

        let res = require_portal_webhook_verification(portal, &headers, &body, SIG_HEADER);

        let (status, _) = res.expect_err("unconfigured secret must REJECT, not accept");
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "missing secret must fail closed with 401"
        );
    }

    #[test]
    fn rejects_invalid_signature_when_secret_set() {
        let _guard = ENV_LOCK.lock().unwrap();
        let portal = "sreality";
        std::env::set_var(env_key(portal), "super-secret-key");

        let body = Bytes::from_static(b"{\"external_id\":\"x\"}");
        let mut headers = HeaderMap::new();
        headers.insert(SIG_HEADER, "sha256=AAAA".parse().unwrap());

        let res = require_portal_webhook_verification(portal, &headers, &body, SIG_HEADER);
        std::env::remove_var(env_key(portal));

        let (status, _) = res.expect_err("invalid signature must REJECT");
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn rejects_missing_signature_header_when_secret_set() {
        let _guard = ENV_LOCK.lock().unwrap();
        let portal = "bezrealitky";
        std::env::set_var(env_key(portal), "super-secret-key");

        let body = Bytes::from_static(b"{\"external_id\":\"x\"}");
        let headers = HeaderMap::new(); // no signature header at all

        let res = require_portal_webhook_verification(portal, &headers, &body, SIG_HEADER);
        std::env::remove_var(env_key(portal));

        let (status, _) = res.expect_err("missing signature header must REJECT");
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn accepts_valid_signature_when_secret_set() {
        let _guard = ENV_LOCK.lock().unwrap();
        let portal = "nehnutelnosti";
        let secret = "super-secret-key";
        std::env::set_var(env_key(portal), secret);

        let body = Bytes::from_static(b"{\"external_id\":\"x\",\"views_count\":3}");
        let mut headers = HeaderMap::new();
        headers.insert(SIG_HEADER, sign(secret, &body).parse().unwrap());

        let res = require_portal_webhook_verification(portal, &headers, &body, SIG_HEADER);
        std::env::remove_var(env_key(portal));

        assert!(res.is_ok(), "a correctly-signed webhook must be accepted");
    }

    // ------------------------------------------------------------------
    // Regression for #2275: the inbound INQUIRY path must not silently drop
    // a lead when the DB write fails. A genuine persistence failure must map
    // to a retry (-> 500), NOT an idempotent ack (-> 200).
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // Replay protection for the per-portal receivers (issue #2330, gap 83-3).
    // These pin `verify_timestamped_portal_webhook` directly (now_unix is
    // injected) so the freshness window is deterministic and wall-clock-free.
    // ------------------------------------------------------------------

    const TS_SECRET: &str = "portal-ts-secret";
    const TS_BODY: &[u8] = br#"{"external_id":"abc","views_count":3}"#;
    const NOW: i64 = 1_700_000_000;
    const TS_SIG_HEADER: &str = "X-Webhook-Signature";

    /// Sign `"{ts}.{body}"` as base64 HMAC-SHA256 — the timestamped per-portal
    /// contract this receiver enforces.
    fn sign_ts(secret: &str, ts: i64, body: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(format!("{ts}.").as_bytes());
        mac.update(body);
        format!("sha256={}", BASE64.encode(mac.finalize().into_bytes()))
    }

    fn ts_headers(sig: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(TS_SIG_HEADER, sig.parse().unwrap());
        headers
    }

    fn verify_ts(ts: i64, sig: &str, now: i64) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
        verify_timestamped_portal_webhook(
            "reality_portal",
            TS_SECRET,
            &ts_headers(sig),
            &Bytes::from_static(TS_BODY),
            TS_SIG_HEADER,
            &ts.to_string(),
            now,
            PORTAL_WEBHOOK_TOLERANCE_SECS,
        )
    }

    #[test]
    fn timestamped_accepts_fresh_valid_signature() {
        let sig = sign_ts(TS_SECRET, NOW, TS_BODY);
        assert!(verify_ts(NOW, &sig, NOW).is_ok());
    }

    #[test]
    fn timestamped_accepts_exact_tolerance_boundary() {
        let ts = NOW - PORTAL_WEBHOOK_TOLERANCE_SECS;
        let sig = sign_ts(TS_SECRET, ts, TS_BODY);
        assert!(
            verify_ts(ts, &sig, NOW).is_ok(),
            "boundary must be inclusive"
        );
    }

    #[test]
    fn timestamped_rejects_stale_delivery() {
        // Correctly signed but too old — the replay case the per-portal
        // receivers previously accepted indefinitely.
        let ts = NOW - PORTAL_WEBHOOK_TOLERANCE_SECS - 1;
        let sig = sign_ts(TS_SECRET, ts, TS_BODY);
        let (status, _) = verify_ts(ts, &sig, NOW).expect_err("stale delivery must be rejected");
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn timestamped_rejects_timestamp_swap_replay() {
        // Attacker captures a valid (old_ts, sig) pair and presents a fresh
        // timestamp header to beat the window while reusing the old signature.
        // Because the timestamp is folded into the HMAC, the swap fails.
        let old_ts = NOW - 10_000;
        let sig = sign_ts(TS_SECRET, old_ts, TS_BODY);
        let (status, _) =
            verify_ts(NOW, &sig, NOW).expect_err("timestamp-swap replay must be rejected");
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn timestamped_rejects_wrong_signature() {
        let (status, _) =
            verify_ts(NOW, "sha256=AAAA", NOW).expect_err("bad signature must be rejected");
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn timestamped_rejects_adversarial_overflow_timestamp() {
        // Regression for the overflow edge — must reject without panicking.
        let sig = sign_ts(TS_SECRET, i64::MIN, TS_BODY);
        let (status, _) =
            verify_ts(i64::MIN, &sig, NOW).expect_err("overflow timestamp must be rejected");
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn legacy_body_only_still_accepted_without_timestamp_header() {
        // Backward-compat (accept-both phase): a sender that has not yet
        // migrated — body-only base64 signature, no X-Webhook-Timestamp — is
        // still accepted so live portal integrations don't break.
        let _guard = ENV_LOCK.lock().unwrap();
        let portal = "reality_portal";
        std::env::set_var(env_key(portal), TS_SECRET);

        let body = Bytes::from_static(TS_BODY);
        let mut headers = HeaderMap::new();
        headers.insert(SIG_HEADER, sign(TS_SECRET, &body).parse().unwrap());

        let res = require_portal_webhook_verification(portal, &headers, &body, SIG_HEADER);
        std::env::remove_var(env_key(portal));

        assert!(
            res.is_ok(),
            "legacy body-only signature must still be accepted during the accept-both rollout"
        );
    }

    /// A minimal `PortalWebhookEvent` for classifier tests (the classifier only
    /// inspects `Some` vs `None`, not the field values).
    fn sample_webhook_event() -> PortalWebhookEvent {
        PortalWebhookEvent {
            id: uuid::Uuid::nil(),
            listing_id: uuid::Uuid::nil(),
            syndication_id: uuid::Uuid::nil(),
            portal: "reality_portal".to_string(),
            event_type: webhook_event_type::INQUIRY.to_string(),
            external_id: Some("ext-1".to_string()),
            payload: serde_json::json!({}),
            processed: false,
            processed_at: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn inquiry_persist_success_is_recorded() {
        let event = Some(sample_webhook_event());
        assert_eq!(
            classify_webhook_persist(Ok(&event)),
            WebhookPersistOutcome::Recorded,
            "a successful write (a row was inserted) must ack the portal"
        );
    }

    #[test]
    fn inquiry_persist_conflict_none_is_idempotent_duplicate() {
        // `record_webhook_event`'s `ON CONFLICT ... DO NOTHING` (migration 00219,
        // #2358) suppresses the insert on a redelivery and returns `Ok(None)`.
        // This is the dedup net that makes #2353's retry escalation safe: it
        // must classify as an idempotent `Duplicate` (ack 200), never as a
        // fresh `Recorded` row (which would double-count) nor a `Retry` loop.
        let none: Option<PortalWebhookEvent> = None;
        assert_eq!(
            classify_webhook_persist(Ok(&none)),
            WebhookPersistOutcome::Duplicate,
            "a suppressed insert (ON CONFLICT DO NOTHING) is a duplicate delivery, not a new lead"
        );
    }

    #[test]
    fn inquiry_persist_db_failure_triggers_retry_not_silent_ack() {
        // `PoolClosed` stands in for any genuine infrastructure/write failure:
        // the lead did NOT reach the DB. On `main`/`dev` this error was swallowed
        // (`let _ = ...`) and the handler still returned `success: true` / 200,
        // silently losing the lead. It must now classify as `Retry` so the
        // handler returns 5xx and the portal re-delivers.
        let err = sqlx::Error::PoolClosed;
        assert_eq!(
            classify_webhook_persist(Err(&err)),
            WebhookPersistOutcome::Retry,
            "a genuine write failure must trigger a retry (5xx), never a silent 200 ack"
        );
    }

    // ------------------------------------------------------------------
    // Regression for #2360: the view path double-counted on replay/retry.
    // The counter increment must run ONLY on a fresh insert; a duplicate
    // delivery (same `(portal, event_type, external_id)`, caught by the partial
    // unique index from migration 00219 / #2358) must classify as `Duplicate` so
    // the handler skips `increment_syndication_stats` and does not inflate the
    // syndication's `total_views` counter (migration 00220). This is the DB-free
    // equivalent of a round-trip "second delivery does not advance the counter"
    // check — the view path branches on exactly this classification, and a full
    // `#[sqlx::test]` round-trip is not runnable in this sandbox (no live DB, and
    // the api-server test build needs the network-gated swagger-ui asset).
    // ------------------------------------------------------------------

    /// Minimal `DatabaseError` that reports SQLSTATE `23505`
    /// (`UniqueViolation`) — the error a replayed/retried delivery hits on its
    /// second `INSERT`. sqlx exposes no public constructor for a Postgres error,
    /// so we implement the trait to exercise the duplicate branch DB-free.
    #[derive(Debug)]
    struct MockUniqueViolation;

    impl std::fmt::Display for MockUniqueViolation {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("duplicate key value violates unique constraint")
        }
    }

    impl std::error::Error for MockUniqueViolation {}

    impl sqlx::error::DatabaseError for MockUniqueViolation {
        fn message(&self) -> &str {
            "duplicate key value violates unique constraint"
        }
        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(std::borrow::Cow::Borrowed("23505"))
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::UniqueViolation
        }
    }

    #[test]
    fn view_duplicate_delivery_classifies_as_duplicate_and_skips_increment() {
        // A replayed / retried delivery hits the unique constraint on the second
        // insert (SQLSTATE 23505). It must classify as `Duplicate` so the handler
        // skips `increment_syndication_stats` — no view-count inflation (#2360).
        let dup = sqlx::Error::Database(Box::new(MockUniqueViolation));
        assert!(
            is_unique_violation(&dup),
            "the mock must present as a genuine 23505 unique violation"
        );
        assert_eq!(
            classify_webhook_persist(Err(&dup)),
            WebhookPersistOutcome::Duplicate,
            "a duplicate view delivery must be classified as Duplicate so the \
             counter is NOT advanced a second time (#2360)"
        );
    }

    #[test]
    fn view_fresh_delivery_classifies_as_recorded_and_counts_once() {
        let event = Some(sample_webhook_event());
        assert_eq!(
            classify_webhook_persist(Ok(&event)),
            WebhookPersistOutcome::Recorded,
            "only a fresh insert may advance the syndication view counter (#2360)"
        );
    }

    #[test]
    fn non_database_error_is_not_a_unique_violation() {
        // Only a real unique-constraint violation may be treated as an
        // idempotent duplicate; any other error must fall through to `Retry`.
        assert!(!is_unique_violation(&sqlx::Error::PoolClosed));
        assert!(!is_unique_violation(&sqlx::Error::RowNotFound));
    }

    // ------------------------------------------------------------------
    // Regression for #2342 finding 2: the residual silent-drop. On dev the
    // inquiry path returned `success:false` / HTTP 200 when the syndication
    // mapping was not found — dropping a lead the same way #2275's DB-error
    // branch did. An unmatched syndication on the lead-bearing inquiry path
    // must now return a retriable 5xx so the portal re-delivers.
    // ------------------------------------------------------------------

    #[test]
    fn inquiry_unmatched_syndication_returns_retriable_5xx_not_silent_ack() {
        let res = inquiry_unmatched_syndication_response();
        let (status, body) = res.expect_err(
            "unmatched syndication on the lead-bearing inquiry path must return a \
             retriable 5xx, not a silent success:false / 200 ack (#2342 finding 2)",
        );
        assert!(
            status.is_server_error(),
            "must be a 5xx so the portal retries; got {status}"
        );
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body.0.code, "LEAD_SYNDICATION_UNMATCHED",
            "stable error code lets the portal / operators distinguish the unmatched-lead case"
        );
    }
}

#[cfg(test)]
mod delivery_dedup_key_tests {
    use super::delivery_dedup_key;
    use serde_json::json;

    #[test]
    fn same_delivery_yields_same_key() {
        let content = json!({"sender_email": "a@example.com", "message": "hi"});
        assert_eq!(
            delivery_dedup_key("ext-1", &content),
            delivery_dedup_key("ext-1", &content)
        );
    }

    #[test]
    fn different_leads_for_same_listing_get_distinct_keys() {
        // Regression: the dedup used to be keyed on the listing's external id
        // alone, so the second lead for a listing was dropped as a duplicate.
        let first = json!({"sender_email": "a@example.com", "message": "hi"});
        let second = json!({"sender_email": "b@example.com", "message": "hello"});
        assert_ne!(
            delivery_dedup_key("ext-1", &first),
            delivery_dedup_key("ext-1", &second)
        );
    }

    #[test]
    fn key_is_scoped_to_listing_and_fits_column() {
        let content = json!({"views_count": 1});
        assert_ne!(
            delivery_dedup_key("ext-1", &content),
            delivery_dedup_key("ext-2", &content)
        );
        let long_id = "x".repeat(1000);
        assert!(delivery_dedup_key(&long_id, &content).chars().count() <= 255);
    }
}

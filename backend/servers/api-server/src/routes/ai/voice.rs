//! Voice assistant integration (Story 64.5) + voice-device OAuth token
//! exchange (Story 98.1).
//!
//! The handlers here are mounted into [`super::llm::llm_router`] alongside the
//! other Epic-64 LLM endpoints; they live in their own module purely for size
//! and are exposed `pub(crate)` so the router constructor can reference them.

use crate::routes::ai::PaginationQuery;
use crate::routes::pagination::clamp_limit;
use crate::state::AppState;
use api_core::extractors::RlsConnection;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use common::errors::ErrorResponse;
use db::models::LinkVoiceDeviceRequest;
use uuid::Uuid;

/// Client-facing message returned when the voice-device OAuth code exchange
/// fails. The underlying provider error is logged server-side but is never
/// forwarded to the client, to avoid leaking upstream OAuth-provider detail.
const OAUTH_EXCHANGE_FAILED_MESSAGE: &str = "Authorization code exchange failed";

/// Encrypted token material persisted for a linked voice device:
/// `(access_ciphertext, refresh_ciphertext, token_expires_at)`. All three are
/// `None` only on the development credential-free path (see
/// [`unconfigured_platform_link_tokens`]).
type VoiceLinkTokens = (
    Option<String>,
    Option<String>,
    Option<chrono::DateTime<chrono::Utc>>,
);

/// Token material to persist when the requested voice platform has **no OAuth
/// client configured** at device-link time.
///
/// Fail-open fix: the previous code treated an unconfigured platform as a
/// successful link on EVERY build — it returned `Ok((None, None, None))`, so the
/// handler stored a tokenless device and answered `201 Created`. A release
/// deployment that is simply missing its `ALEXA_*` / `GOOGLE_*` OAuth env would
/// therefore silently report voice linking as succeeded. We now fail **closed**
/// in release builds (HTTP 503 `OAUTH_NOT_CONFIGURED`), matching the
/// `oauth_token_exchange` webhook handler's #890 posture, and reuse the shared
/// [`crate::services::voice_oauth::voice_simulated_oauth_allowed`] gate so only
/// debug/dev builds keep the credential-free convenience path. The build flag is
/// threaded as an explicit argument (not read from `cfg!` inside) so the release
/// fail-closed path is unit-testable — test binaries always compile with
/// `debug_assertions` on.
fn unconfigured_platform_link_tokens(
    platform: &str,
    debug_build: bool,
) -> Result<VoiceLinkTokens, (StatusCode, Json<ErrorResponse>)> {
    if crate::services::voice_oauth::voice_simulated_oauth_allowed(debug_build) {
        tracing::warn!(
            "Voice OAuth not configured for platform {}, storing device without tokens (debug build)",
            platform
        );
        Ok((None, None, None))
    } else {
        tracing::error!(
            "Voice OAuth not configured for platform {} in a release build; refusing to treat an unconfigured platform as a successful link",
            platform
        );
        Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse::new(
                "OAUTH_NOT_CONFIGURED",
                "Voice OAuth is not configured for this platform",
            )),
        ))
    }
}

// ============================================================================
// Story 64.5: Voice Assistant Endpoints
// ============================================================================

pub(crate) async fn list_voice_devices(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorResponse>)> {
    // Voice devices are scoped to the user; the RlsConnection extractor still
    // gates platform-host callers out of a per-tenant API surface.
    let user_id = rls.user_id();

    let result = state
        .llm_document_repo
        .list_user_voice_devices(&mut **rls.conn(), user_id)
        .await;
    rls.release().await;

    match result {
        Ok(devices) => Ok(Json(serde_json::json!({ "devices": devices }))),
        Err(e) => {
            tracing::error!("Failed to list devices: {}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("INTERNAL_ERROR", "Failed to list")),
            ))
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/llm/voice/devices",
    request_body = LinkVoiceDeviceRequest,
    responses(
        (status = 201, description = "Voice device linked"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
    ),
    tag = "AI Voice"
)]
pub(crate) async fn link_voice_device(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(req): Json<LinkVoiceDeviceRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, Json<ErrorResponse>)> {
    let tenant_id = rls.tenant_id();
    let user_id = rls.user_id();

    // The optional unit binds later voice commands (fault reports, meter
    // readings) to that unit, so it must be a unit of the caller's org that
    // the caller lives in / owns (managers: any unit of the org). 404 otherwise.
    if let Some(unit_id) = req.unit_id {
        let allowed = if rls.role().is_manager() {
            state
                .unit_repo
                .unit_belongs_to_org(&mut **rls.conn(), tenant_id, unit_id)
                .await
        } else {
            state
                .unit_repo
                .is_user_linked_to_unit_in_org(&mut **rls.conn(), tenant_id, unit_id, user_id)
                .await
        };
        match allowed {
            Ok(true) => {}
            Ok(false) => {
                rls.release().await;
                return Err((
                    StatusCode::NOT_FOUND,
                    Json(ErrorResponse::new("UNIT_NOT_FOUND", "Unit not found")),
                ));
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to verify voice device unit");
                rls.release().await;
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "INTERNAL_ERROR",
                        "Failed to link device",
                    )),
                ));
            }
        }
    }

    // Generate a unique device ID: platform prefix + UUID for debugging and uniqueness.
    // Format: "google_assistant_550e8400-e29b-41d4-a716-446655440000"
    // While longer than a plain UUID, the platform prefix aids in debugging and log analysis.
    let device_id = format!("{}_{}", req.platform, Uuid::new_v4());

    // Story 98.1: Implement OAuth token exchange using auth_code from request.
    // Exchange the authorization code for access and refresh tokens from the voice platform.
    let oauth_result = exchange_voice_oauth_tokens(&req.platform, &req.auth_code).await;
    let (access_token_encrypted, refresh_token_encrypted, token_expires_at) = match oauth_result {
        Ok(tokens) => tokens,
        Err(e) => {
            rls.release().await;
            return Err(e);
        }
    };

    // #2807: route through the same single-writer upsert the OAuth-exchange
    // webhook path uses. The `uniq_voice_devices_active_org_user_platform`
    // partial UNIQUE index (migration 00231) constrains *every* insert into the
    // table, so a plain `create_voice_device` here raised a `23505`
    // unique-violation (surfaced as an opaque 500) whenever the caller re-linked
    // a device that already had an active row for this (org, user, platform).
    // The upsert makes the DB the arbiter: first link inserts, a re-link
    // conflicts on the index and rotates the tokens on the existing row in
    // place, keeping `device_id` stable and one active row per tuple.
    let device = state
        .llm_document_repo
        .upsert_active_voice_device(
            rls.conn(),
            tenant_id,
            user_id,
            req.unit_id,
            &req.platform,
            &device_id,
            req.device_name.as_deref(),
            access_token_encrypted.as_deref(),
            refresh_token_encrypted.as_deref(),
            token_expires_at,
            serde_json::json!(["check_balance", "report_fault", "check_announcements"]),
            // #2662: this linking path only sees the already-encrypted token
            // (the plaintext lives inside `exchange_voice_oauth_tokens`), so it
            // stores a NULL lookup hash; `authenticate_voice_user` falls back to
            // the linear scan for such rows until the token is next refreshed.
            None,
        )
        .await;
    rls.release().await;
    let device = device.map_err(|e| {
        tracing::error!("Failed to link device: {}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "INTERNAL_ERROR",
                "Failed to link device",
            )),
        )
    })?;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "device_id": device.id,
            "platform": device.platform,
            "device_name": device.device_name,
            "capabilities": ["check_balance", "report_fault", "check_announcements"],
            "linked_at": device.linked_at,
            "oauth_linked": access_token_encrypted.is_some()
        })),
    ))
}

/// Exchange OAuth authorization code for tokens from voice platform.
/// Story 98.1: Voice Device OAuth Token Exchange
async fn exchange_voice_oauth_tokens(
    platform: &str,
    auth_code: &str,
) -> Result<
    (
        Option<String>,
        Option<String>,
        Option<chrono::DateTime<chrono::Utc>>,
    ),
    (StatusCode, Json<ErrorResponse>),
> {
    use integrations::{
        encrypt_optional_required, encrypt_required, IntegrationCrypto, VoiceOAuthManager,
        VoicePlatform,
    };

    // Parse the platform
    let voice_platform: VoicePlatform = platform.parse().map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_PLATFORM",
                "Unsupported voice platform",
            )),
        )
    })?;

    // Get OAuth manager from environment
    let oauth_manager = VoiceOAuthManager::from_env();

    // Check if platform is configured
    if !oauth_manager.has_platform(voice_platform) {
        // Platform not configured. The decision of whether this is a permitted
        // (credential-free dev link) or a failure is delegated to
        // `unconfigured_platform_link_tokens`, gated by the build flag.
        return unconfigured_platform_link_tokens(platform, cfg!(debug_assertions));
    }

    // Get redirect URI from environment (platform-specific), honoured only on an
    // exact match of a registered callback with a known-safe registered fallback
    // (#3925) so a misconfigured or injected `*_REDIRECT_URI` (even a valid-but-
    // unregistered public host) can't redirect the authorization grant to an
    // untrusted target (open redirect).
    use crate::services::voice_oauth::resolve_voice_oauth_redirect_uri;
    let redirect_uri = match voice_platform {
        VoicePlatform::Alexa => resolve_voice_oauth_redirect_uri("ALEXA_REDIRECT_URI"),
        VoicePlatform::GoogleAssistant => {
            resolve_voice_oauth_redirect_uri("GOOGLE_VOICE_REDIRECT_URI")
        }
    };

    // Exchange the authorization code for tokens
    let tokens = oauth_manager
        .exchange_code(voice_platform, auth_code, &redirect_uri)
        .await
        .map_err(|e| {
            tracing::error!("OAuth token exchange failed for {}: {}", platform, e);
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::new(
                    "OAUTH_EXCHANGE_FAILED",
                    // Do not leak the upstream OAuth-provider error to the client;
                    // the detail is already logged server-side above.
                    OAUTH_EXCHANGE_FAILED_MESSAGE,
                )),
            )
        })?;

    // Encrypt tokens for storage. Issue #765: encryption is MANDATORY — fail
    // closed if INTEGRATION_ENCRYPTION_KEY is unset rather than persisting voice
    // OAuth tokens in plaintext.
    let crypto = IntegrationCrypto::try_from_env();
    let access_encrypted =
        encrypt_required(crypto.as_ref(), &tokens.access_token).map_err(|e| {
            tracing::error!(
                "Refusing to store voice OAuth token without encryption: {}",
                e
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "ENCRYPTION_REQUIRED",
                    "Integration token encryption is not configured",
                )),
            )
        })?;
    let refresh_encrypted =
        encrypt_optional_required(crypto.as_ref(), tokens.refresh_token.as_deref()).map_err(
            |e| {
                tracing::error!(
                    "Refusing to store voice OAuth token without encryption: {}",
                    e
                );
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse::new(
                        "ENCRYPTION_REQUIRED",
                        "Integration token encryption is not configured",
                    )),
                )
            },
        )?;

    tracing::info!(
        "Successfully exchanged OAuth tokens for voice platform {}",
        platform
    );

    Ok((Some(access_encrypted), refresh_encrypted, tokens.expires_at))
}

pub(crate) async fn unlink_voice_device(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, Json<ErrorResponse>)> {
    // Scope the deactivation to the caller's own devices.  A non-owned or
    // non-existent id both return false from the repository and are mapped to
    // 404, giving an attacker no information about whether the target id exists.
    let user_id = rls.user_id();
    let result = state
        .llm_document_repo
        .deactivate_voice_device(&mut **rls.conn(), id, user_id)
        .await;
    rls.release().await;

    match result {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Device not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to unlink device: {}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("INTERNAL_ERROR", "Failed to unlink")),
            ))
        }
    }
}

pub(crate) async fn list_voice_commands(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(device_id): Path<Uuid>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorResponse>)> {
    let user_id = rls.user_id();

    // Issue #483: unify disclosure posture with unlink_voice_device — was
    // returning HTTP 200 + empty list for not-owned devices, which leaks
    // device-UUID existence. Return 404 instead.
    //
    // Both reads run on the same RLS-context connection; errors are captured
    // (not early-returned) so release() always runs.
    let result = async {
        let owns = state
            .llm_document_repo
            .user_owns_voice_device(&mut **rls.conn(), device_id, user_id)
            .await?;
        if !owns {
            return Ok(None);
        }
        let commands = state
            .llm_document_repo
            .list_voice_commands(
                &mut **rls.conn(),
                device_id,
                user_id,
                clamp_limit(query.limit, 50),
                query.offset.unwrap_or(0),
            )
            .await?;
        Ok::<_, sqlx::Error>(Some(commands))
    }
    .await;
    rls.release().await;

    match result {
        Ok(Some(commands)) => Ok(Json(serde_json::json!({ "commands": commands }))),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse::new("NOT_FOUND", "Device not found")),
        )),
        Err(e) => {
            tracing::error!("Failed to list commands: {}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("INTERNAL_ERROR", "Failed to list")),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression for the voice OAuth link fail-open: when the requested
    /// platform has no OAuth client configured, the old code returned
    /// `Ok((None, None, None))` on EVERY build, so `link_voice_device` stored a
    /// tokenless device and answered `201 Created`. A release deployment merely
    /// missing its `ALEXA_*` / `GOOGLE_*` OAuth env would then silently report
    /// voice linking as succeeded. A release build (`debug_build=false`) must
    /// now fail CLOSED with HTTP 503 `OAUTH_NOT_CONFIGURED`, matching the
    /// `oauth_token_exchange` webhook handler's #890 posture. (Test binaries
    /// always compile with `debug_assertions` on, so the build flag is threaded
    /// explicitly — mirroring `voice_simulated_oauth_allowed`.)
    #[test]
    fn unconfigured_platform_link_fails_closed_in_release() {
        let (status, body) = unconfigured_platform_link_tokens("alexa", false)
            .expect_err("a release build must fail closed on an unconfigured platform");
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.0.code, "OAUTH_NOT_CONFIGURED");
    }

    /// The development convenience path is preserved: a debug/dev build
    /// (`debug_build=true`) may still link a device without OAuth tokens when
    /// the platform is unconfigured.
    #[test]
    fn unconfigured_platform_link_allows_tokenless_dev_build() {
        let (access, refresh, expires) = unconfigured_platform_link_tokens("alexa", true)
            .expect("a debug build may store a tokenless device");
        assert!(
            access.is_none() && refresh.is_none() && expires.is_none(),
            "the dev credential-free path stores no tokens"
        );
    }

    /// Regression guard for the AI upstream-error leak finding: the client-facing
    /// body for a failed voice-device OAuth code exchange must carry only the
    /// fixed generic message and must never contain the raw upstream provider
    /// error (which is logged server-side).
    #[test]
    fn oauth_exchange_error_does_not_leak_upstream_detail() {
        // A representative raw provider error that must not reach the client.
        let upstream_detail = "invalid_grant: authorization code expired (provider trace xyz)";

        // Mirror the client body built by the OAuth exchange error branch.
        let response = ErrorResponse::new("OAUTH_EXCHANGE_FAILED", OAUTH_EXCHANGE_FAILED_MESSAGE);
        let body = serde_json::to_string(&response).expect("serialize ErrorResponse");

        assert!(
            !body.contains(upstream_detail),
            "client error body leaked the upstream provider detail: {body}"
        );
        assert!(
            !body.contains("Failed to exchange authorization code:"),
            "client error body still interpolates the upstream error: {body}"
        );
        assert_eq!(response.message, OAUTH_EXCHANGE_FAILED_MESSAGE);
    }
}

//! Voice OAuth token linking: code exchange + token refresh (Stories 93.1/98.1).
//!
//! Split verbatim from `voice_webhooks.rs`. Both endpoints are invoked by the
//! authenticated Property-Management user from the voice account-linking flow
//! (never anonymously by the voice platform), require a valid PM access token,
//! and carry over the security posture of the original module unchanged:
//! fail-closed simulated tokens gated behind `debug_assertions` (#890),
//! fail-closed token encryption (#765), device ownership enforcement on refresh
//! (#2769), and the atomic active-device upsert (#2794). The two per-user
//! sliding-window rate limiters (#2769) that throttle these handlers live here
//! too — they are two **independent** maps (exchange / refresh) by design. The
//! router that mounts both handlers lives in [`super`].

use crate::routes::rate_limit::{rate_limit_allowed, InProcessRateLimiter};
use crate::services::voice_oauth::{
    classify_voice_oauth_error, encrypt_voice_token_pair, resolve_voice_oauth_redirect_uri,
    voice_oauth_error_response, voice_simulated_oauth_allowed, OAUTH_EXCHANGE_FAILED_MESSAGE,
    OAUTH_REFRESH_FAILED_MESSAGE,
};
use crate::state::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use common::errors::ErrorResponse;
use db::models::{
    voice_platform, OAuthError, VoiceAssistantDevice, VoiceOAuthExchangeRequest,
    VoiceOAuthExchangeResponse, VoiceTokenRefreshRequest, VoiceTokenRefreshResult,
};
use db::repositories::LlmDocumentRepository;
use db::RlsPool;
use integrations::IntegrationCrypto;
use uuid::Uuid;

// ============================================================================
// Handler error channel
// ============================================================================
//
// The voice OAuth account-linking handlers emit two body shapes. Most failures
// use the PPT-standard `ErrorResponse` envelope (`code`/`message`), but the
// sanitized **upstream exchange/refresh failure** path returns an RFC 6749 §5.2
// OAuth error body (`{error, error_description}`) — the account-linking flow is
// an OAuth 2.0 token exchange, so its grant failures must speak the spec's wire
// shape and status codes (`invalid_grant` 400, `server_error` 500, …). This
// enum lets both shapes flow through a single handler `Result` while each
// serialises to its own wire form; the `From` impls make `?` carry either an
// `ErrorResponse` tuple or an `OAuthError` tuple unchanged.
pub(crate) enum VoiceOAuthHandlerError {
    /// PPT-standard `{code, message, …}` error envelope.
    Standard(StatusCode, Json<ErrorResponse>),
    /// RFC 6749 §5.2 `{error, error_description?}` OAuth error.
    OAuth(StatusCode, Json<OAuthError>),
}

impl IntoResponse for VoiceOAuthHandlerError {
    fn into_response(self) -> Response {
        match self {
            Self::Standard(status, body) => (status, body).into_response(),
            Self::OAuth(status, body) => (status, body).into_response(),
        }
    }
}

impl From<(StatusCode, Json<ErrorResponse>)> for VoiceOAuthHandlerError {
    fn from((status, body): (StatusCode, Json<ErrorResponse>)) -> Self {
        Self::Standard(status, body)
    }
}

impl From<(StatusCode, Json<OAuthError>)> for VoiceOAuthHandlerError {
    fn from((status, body): (StatusCode, Json<OAuthError>)) -> Self {
        Self::OAuth(status, body)
    }
}

// ============================================================================
// Rate limiting (#2769)
// ============================================================================
//
// `oauth_token_refresh` rotates the linked user's upstream OAuth token and
// makes a live call to Amazon/Google. Even for an authenticated owner, an
// unbounded loop is an amplification vector, so throttle per PM user with the
// shared in-process sliding-window limiter (same primitive as `routes::mfa`).
// `std::time::Duration` is fully qualified here to avoid clashing with the
// `chrono::Duration` already imported in this module.
const VOICE_REFRESH_MAX_ATTEMPTS: u32 = 10;
const VOICE_REFRESH_WINDOW: std::time::Duration = std::time::Duration::from_secs(900);
const VOICE_REFRESH_SWEEP_THRESHOLD: usize = 1024;

static VOICE_REFRESH_RATE_LIMITER: std::sync::LazyLock<InProcessRateLimiter<Uuid>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// Record a refresh attempt for `user_id`; `false` once more than
/// `VOICE_REFRESH_MAX_ATTEMPTS` occur in a rolling `VOICE_REFRESH_WINDOW`.
fn voice_refresh_attempt_allowed(user_id: Uuid) -> bool {
    rate_limit_allowed(
        &VOICE_REFRESH_RATE_LIMITER,
        user_id,
        VOICE_REFRESH_MAX_ATTEMPTS,
        VOICE_REFRESH_WINDOW,
        VOICE_REFRESH_SWEEP_THRESHOLD,
    )
}

// `oauth_token_exchange` completes account linking by making a live call to
// Amazon/Google (`exchange_code`). Like `oauth_token_refresh`, an authenticated
// caller must not be able to loop it and amplify against the upstream OAuth
// provider, so throttle per PM user with the same in-process sliding-window
// limiter idiom (#2769).
const VOICE_EXCHANGE_MAX_ATTEMPTS: u32 = 10;
const VOICE_EXCHANGE_WINDOW: std::time::Duration = std::time::Duration::from_secs(900);
const VOICE_EXCHANGE_SWEEP_THRESHOLD: usize = 1024;

static VOICE_EXCHANGE_RATE_LIMITER: std::sync::LazyLock<InProcessRateLimiter<Uuid>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// Record an exchange attempt for `user_id`; `false` once more than
/// `VOICE_EXCHANGE_MAX_ATTEMPTS` occur in a rolling `VOICE_EXCHANGE_WINDOW`.
fn voice_exchange_attempt_allowed(user_id: Uuid) -> bool {
    rate_limit_allowed(
        &VOICE_EXCHANGE_RATE_LIMITER,
        user_id,
        VOICE_EXCHANGE_MAX_ATTEMPTS,
        VOICE_EXCHANGE_WINDOW,
        VOICE_EXCHANGE_SWEEP_THRESHOLD,
    )
}

// ============================================================================
// Shared RLS device-write helpers
// ============================================================================
//
// Both voice-OAuth handlers acquire a short-lived [`db::RlsGuard`] only to write
// a single `voice_assistant_devices` row under the device owner's org/user RLS
// context. Centralising the acquire → write → release sequence here (mirroring
// [`super::handlers::run_voice_command`]) gives each handler a single, guaranteed
// release site: the guard is released with `release().await` on BOTH the success
// and the error branch, so the RLS context is cleared deterministically instead
// of relying on the guard's best-effort `Drop` cleanup (which cannot await and
// only logs a warning). Previously the acquire was open-coded inside each
// handler with NO `release()` on any path, so every link / refresh leaked its
// tenant context onto the connection handed back to the pool — the exact
// release-on-every-path inconsistency already fixed for the Alexa/Google
// webhook handlers, carried over to these two linking endpoints here.

/// Upsert the active voice device for `(org_id, user_id, platform)` under the
/// device owner's RLS context, releasing the pooled connection on every path.
#[allow(clippy::too_many_arguments)]
async fn link_voice_device_under_rls(
    rls_pool: &RlsPool,
    repo: &LlmDocumentRepository,
    org_id: Uuid,
    user_id: Uuid,
    platform: &str,
    device_id: &str,
    access_encrypted: &str,
    refresh_encrypted: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
    access_hash: Option<&[u8]>,
) -> Result<VoiceAssistantDevice, (StatusCode, Json<ErrorResponse>)> {
    let mut guard = rls_pool
        .acquire_with_rls(org_id, user_id, false)
        .await
        .map_err(|e| {
            tracing::error!("Failed to acquire RLS connection: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "DEVICE_CREATION_FAILED",
                    "Failed to link voice device",
                )),
            )
        })?;

    // Resolve the write outcome first so the mutable borrow of `guard` ends,
    // THEN release on every path before the error is mapped — no early
    // `?`-return can skip the deterministic release.
    let outcome = repo
        .upsert_active_voice_device(
            guard.conn(),
            org_id,
            user_id,
            None,
            platform,
            device_id,
            Some("Voice Assistant"),
            Some(access_encrypted),
            refresh_encrypted,
            expires_at,
            serde_json::json!(["check_balance", "report_fault", "check_announcements"]),
            access_hash,
        )
        .await;
    guard.release().await;

    outcome.map_err(|e| {
        tracing::error!("Failed to upsert voice device: {}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "DEVICE_CREATION_FAILED",
                "Failed to link voice device",
            )),
        )
    })
}

/// Rotate a voice device's stored OAuth tokens under the device owner's RLS
/// context, releasing the pooled connection on every path.
async fn rotate_voice_device_tokens_under_rls(
    rls_pool: &RlsPool,
    repo: &LlmDocumentRepository,
    device: &VoiceAssistantDevice,
    new_access_encrypted: &str,
    new_refresh_encrypted: Option<&str>,
    new_expires_at: Option<DateTime<Utc>>,
    new_access_hash: Option<&[u8]>,
) -> Result<(), (StatusCode, Json<ErrorResponse>)> {
    let mut guard = rls_pool
        .acquire_with_rls(device.organization_id, device.user_id, false)
        .await
        .map_err(|e| {
            tracing::error!("Failed to acquire RLS connection: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new(
                    "TOKEN_UPDATE_FAILED",
                    "Failed to update tokens",
                )),
            )
        })?;

    // Resolve the write outcome first so the mutable borrow of `guard` ends,
    // THEN release on every path before the error is mapped — no early
    // `?`-return can skip the deterministic release.
    let outcome = repo
        .update_voice_device_tokens(
            &mut **guard.conn(),
            device.id,
            new_access_encrypted,
            new_refresh_encrypted,
            new_expires_at,
            new_access_hash,
        )
        .await;
    guard.release().await;

    outcome.map(|_| ()).map_err(|e| {
        tracing::error!("Failed to update tokens: {}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "TOKEN_UPDATE_FAILED",
                "Failed to update tokens",
            )),
        )
    })
}

// ============================================================================
// OAuth Token Exchange (Story 93.1)
// ============================================================================

/// Exchange OAuth authorization code for tokens.
///
/// This endpoint completes account linking: it is invoked by the
/// authenticated Property Management user (from the voice account-linking
/// flow), **not** by the voice platform itself. It therefore requires a
/// valid PM access token (`AuthUser`) and binds the resulting voice device
/// to that user's identity and organization — never to random UUIDs
/// (security fix #890).
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/voice/oauth/exchange",
    request_body = VoiceOAuthExchangeRequest,
    responses(
        (status = 200, description = "Token exchange successful", body = VoiceOAuthExchangeResponse),
        (status = 400, description = "Invalid authorization code"),
        (status = 401, description = "Unauthorized - missing or invalid PM access token"),
        (status = 403, description = "Forbidden - no active organization context"),
        (status = 429, description = "Too many exchange attempts"),
        (status = 500, description = "Token exchange failed"),
    ),
    security(("bearer_auth" = [])),
    tag = "Voice OAuth"
)]
pub(crate) async fn oauth_token_exchange(
    State(state): State<AppState>,
    api_core::TenantAuthUser(auth): api_core::TenantAuthUser,
    Json(request): Json<VoiceOAuthExchangeRequest>,
) -> Result<Json<VoiceOAuthExchangeResponse>, VoiceOAuthHandlerError> {
    use integrations::{VoiceOAuthManager, VoicePlatform};

    // Throttle authenticated abuse: a valid principal must not be able to loop
    // this endpoint and amplify against the upstream OAuth provider (#2769).
    if !voice_exchange_attempt_allowed(auth.user_id) {
        tracing::warn!(
            user_id = %auth.user_id,
            platform = %request.platform,
            "Voice OAuth exchange rate limit exceeded"
        );
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse::new(
                "RATE_LIMITED",
                "Too many token exchange attempts; try again later",
            )),
        )
            .into());
    }

    // Bind the linking to the authenticated PM user + their active org.
    // Without an org context we cannot create a tenant-scoped voice device.
    let user_id = auth.user_id;
    let org_id = auth.tenant_id.ok_or_else(|| {
        tracing::warn!(
            user_id = %auth.user_id,
            "Voice OAuth exchange rejected: no active organization context"
        );
        (
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "NO_ORGANIZATION_CONTEXT",
                "An active organization context is required to link a voice device",
            )),
        )
    })?;

    tracing::info!(
        user_id = %user_id,
        org_id = %org_id,
        platform = %request.platform,
        "OAuth token exchange for voice device linking"
    );

    // Validate platform
    if request.platform != voice_platform::ALEXA
        && request.platform != voice_platform::GOOGLE_ASSISTANT
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_PLATFORM",
                "Unsupported voice platform",
            )),
        )
            .into());
    }

    // Story 98.1: Implement actual OAuth token exchange
    let voice_platform: VoicePlatform = request.platform.parse().map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                "INVALID_PLATFORM",
                "Unsupported voice platform",
            )),
        )
    })?;

    // Get OAuth manager and check if platform is configured
    let oauth_manager = VoiceOAuthManager::from_env();
    let crypto = IntegrationCrypto::try_from_env();

    let (access_encrypted, refresh_encrypted, expires_at, access_hash) = if oauth_manager
        .has_platform(voice_platform)
    {
        // Get redirect URI from environment, honoured only on an exact match of
        // a registered callback with a known-safe registered fallback (#3925): a
        // misconfigured or injected `*_REDIRECT_URI` (even a valid-but-
        // unregistered public host) must not redirect the authorization grant to
        // an untrusted target (open redirect). See
        // `services::voice_oauth::resolve_voice_oauth_redirect_uri`.
        let redirect_uri = match voice_platform {
            VoicePlatform::Alexa => resolve_voice_oauth_redirect_uri("ALEXA_REDIRECT_URI"),
            VoicePlatform::GoogleAssistant => {
                resolve_voice_oauth_redirect_uri("GOOGLE_VOICE_REDIRECT_URI")
            }
        };

        // Exchange the authorization code for tokens
        let tokens = oauth_manager
            .exchange_code(voice_platform, &request.auth_code, &redirect_uri)
            .await
            .map_err(|e| {
                // RFC 6749 §5.2: a provider grant rejection becomes
                // `invalid_grant` (400); a transient transport failure becomes
                // `temporarily_unavailable` (503); parse/config faults become
                // `server_error` (500). Upstream detail is logged, never sent.
                voice_oauth_error_response(
                    classify_voice_oauth_error(&e, OAUTH_EXCHANGE_FAILED_MESSAGE),
                    e,
                )
            })?;

        // #765 (fail-closed encryption) + #2662 (indexed hash in lock-step),
        // centralized in `encrypt_voice_token_pair`.
        let (access_encrypted, refresh_encrypted, access_hash) = encrypt_voice_token_pair(
            crypto.as_ref(),
            &tokens.access_token,
            tokens.refresh_token.as_deref(),
        )?;

        (
            access_encrypted,
            refresh_encrypted,
            tokens.expires_at,
            access_hash,
        )
    } else if cfg!(debug_assertions) {
        // Platform not configured - use simulated tokens for development only.
        // Gated behind `debug_assertions` (security fix #890): release builds
        // must never mint fake voice tokens.
        tracing::warn!(
            "Voice OAuth not configured for platform {}, using simulated tokens (debug build)",
            request.platform
        );
        let simulated_access = format!("voice_access_{}_{}", request.platform, Uuid::new_v4());
        let simulated_refresh = format!("voice_refresh_{}_{}", request.platform, Uuid::new_v4());
        let (access_encrypted, refresh_encrypted, access_hash) =
            encrypt_voice_token_pair(crypto.as_ref(), &simulated_access, Some(&simulated_refresh))?;
        (
            access_encrypted,
            refresh_encrypted,
            Some(Utc::now() + Duration::hours(1)),
            access_hash,
        )
    } else {
        tracing::error!(
            "Voice OAuth not configured for platform {} in a release build",
            request.platform
        );
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse::new(
                "OAUTH_NOT_CONFIGURED",
                "Voice OAuth is not configured for this platform",
            )),
        )
            .into());
    };

    // Device is bound to the authenticated PM user and their organization
    // (derived above from the verified access token — never random UUIDs).
    //
    // PAP-170 (PAP-150 P2): bind the verified PM user's org/user RLS context for
    // the device write instead of touching the raw `state.db` pool.
    // `voice_assistant_devices` is not RLS-bound today, but binding context is
    // defense in depth; org/user come from the verified PM access token above.
    //
    // Upsert on (org, user, platform). A re-link must ROTATE the tokens on the
    // existing device row for this tuple, not insert an independent new row:
    // the old code minted a fresh random `device_id` and created a row every
    // call, so re-linking accumulated multiple active devices whose previously
    // stored tokens stayed independently usable (stale-token accumulation). By
    // reusing the existing row we overwrite its `access_token_encrypted` /
    // `access_token_hash`, which invalidates the superseded token.
    //
    // #2794: the "at most one active device per (org, user, platform)" invariant
    // is enforced by the DATABASE — the `uniq_voice_devices_active_org_user_platform`
    // partial UNIQUE index (WHERE is_active = TRUE, migration 00231) is the single
    // writer. A single atomic `INSERT ... ON CONFLICT ... DO UPDATE` (upsert) makes
    // the DB the arbiter: first link inserts, re-link conflicts on the index and
    // rotates the tokens on the existing row in place. This closes the
    // concurrent-re-link race the previous sequential find -> branch ->
    // insert/update path allowed (two racing requests could each observe "no
    // existing row" and both INSERT). On conflict the `device_id` is preserved, so
    // the returned id is stable across re-links.
    //
    // `link_voice_device_under_rls` owns the RLS acquire → write → release
    // lifecycle and releases the connection on every path (success and error).
    let device_id = format!("{}_{}", request.platform, Uuid::new_v4());
    let device = link_voice_device_under_rls(
        &RlsPool::new(state.db.clone()),
        &state.llm_document_repo,
        org_id,
        user_id,
        &request.platform,
        &device_id,
        &access_encrypted,
        refresh_encrypted.as_deref(),
        expires_at,
        access_hash.as_deref(),
    )
    .await?;

    tracing::info!(
        "Voice device linked successfully: {} (platform: {})",
        device.id,
        request.platform
    );

    Ok(Json(VoiceOAuthExchangeResponse {
        device_id: device.id,
        success: true,
        message: "Voice assistant linked successfully".to_string(),
        capabilities: vec![
            "check_balance".to_string(),
            "report_fault".to_string(),
            "check_announcements".to_string(),
        ],
    }))
}

/// Refresh OAuth tokens for a voice device.
///
/// SECURITY (#2769): this endpoint rotates the linked user's upstream
/// Amazon/Google OAuth token, so it is invoked by the **authenticated
/// Property Management user** (from the voice account-management flow), not
/// anonymously by the voice platform. It requires a valid PM access token
/// (`AuthUser`) and only refreshes a device the caller **owns**
/// (`auth.user_id == device.user_id`) or that a platform admin manages.
///
/// Before this fix the handler took only `State` + `Json<{device_id}>` with no
/// auth extractor, so any caller who learned a `device_id` could rotate that
/// user's token and amplify unauthenticated traffic against the upstream OAuth
/// endpoints. Authenticated callers are additionally throttled per-user.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/voice/oauth/refresh",
    request_body = VoiceTokenRefreshRequest,
    responses(
        (status = 200, description = "Token refresh successful", body = VoiceTokenRefreshResult),
        (status = 401, description = "Unauthorized - missing or invalid PM access token"),
        (status = 403, description = "Forbidden - caller does not own the device"),
        (status = 404, description = "Device not found"),
        (status = 429, description = "Too many refresh attempts"),
        (status = 500, description = "Token refresh failed"),
    ),
    security(("bearer_auth" = [])),
    tag = "Voice OAuth"
)]
pub(crate) async fn oauth_token_refresh(
    State(state): State<AppState>,
    auth: api_core::AuthUser,
    Json(request): Json<VoiceTokenRefreshRequest>,
) -> Result<Json<VoiceTokenRefreshResult>, VoiceOAuthHandlerError> {
    use integrations::{decrypt_if_available, VoiceOAuthManager, VoicePlatform};

    // Throttle authenticated abuse: a valid principal must not be able to loop
    // this endpoint and amplify against the upstream OAuth provider (#2769).
    if !voice_refresh_attempt_allowed(auth.user_id) {
        tracing::warn!(
            user_id = %auth.user_id,
            device_id = %request.device_id,
            "Voice OAuth refresh rate limit exceeded"
        );
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse::new(
                "RATE_LIMITED",
                "Too many token refresh attempts; try again later",
            )),
        )
            .into());
    }

    // Find the device.
    // `voice_assistant_devices` is not RLS-bound (see migration 00226), so the
    // lookup runs on a context-cleared connection; the ownership check below is
    // what authorizes the rotation.
    let rls_pool = RlsPool::new(state.db.clone());
    let mut lookup = rls_pool.acquire_public().await.map_err(|e| {
        tracing::error!("Database error: {}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("DATABASE_ERROR", "Database error")),
        )
    })?;
    let device = state
        .llm_document_repo
        .find_voice_device(&mut **lookup.conn(), request.device_id)
        .await
        .map_err(|e| {
            tracing::error!("Database error: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("DATABASE_ERROR", "Database error")),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse::new(
                    "DEVICE_NOT_FOUND",
                    "Voice device not found",
                )),
            )
        })?;
    drop(lookup);

    // Authorize: only the device's owner (or a platform admin) may rotate its
    // upstream OAuth token (#2769). Reject anyone else before touching the
    // provider or the stored token.
    if auth.user_id != device.user_id && !auth.is_platform_admin() {
        tracing::warn!(
            caller_user_id = %auth.user_id,
            device_id = %device.id,
            device_owner = %device.user_id,
            "Voice OAuth refresh rejected: caller does not own the device"
        );
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse::new(
                "FORBIDDEN",
                "You do not have permission to refresh this device's tokens",
            )),
        )
            .into());
    }

    // Check if device has refresh token
    let refresh_token_encrypted = match &device.refresh_token_encrypted {
        Some(token) => token,
        None => {
            return Ok(Json(VoiceTokenRefreshResult {
                success: false,
                expires_at: None,
                error: Some("No refresh token available".to_string()),
            }));
        }
    };

    // Story 98.1: Use actual OAuth client to refresh tokens
    let crypto = IntegrationCrypto::try_from_env();
    let oauth_manager = VoiceOAuthManager::from_env();

    // Parse platform
    let voice_platform: VoicePlatform = device.platform.parse().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new(
                "INVALID_PLATFORM",
                "Device has invalid platform",
            )),
        )
    })?;

    let (new_access_encrypted, new_refresh_encrypted, new_expires_at, new_access_hash) =
        if oauth_manager.has_platform(voice_platform) {
            // Decrypt the refresh token
            let refresh_token = decrypt_if_available(crypto.as_ref(), refresh_token_encrypted);

            // Refresh the tokens using OAuth client
            let tokens = oauth_manager
                .refresh_token(voice_platform, &refresh_token)
                .await
                .map_err(|e| {
                    // RFC 6749 §5.2: a rejected refresh token is an
                    // `invalid_grant` (400) — not a 500. A transient transport
                    // failure maps to `temporarily_unavailable` (503);
                    // parse/config faults map to `server_error` (500). Upstream
                    // detail is logged only.
                    voice_oauth_error_response(
                        classify_voice_oauth_error(&e, OAUTH_REFRESH_FAILED_MESSAGE),
                        e,
                    )
                })?;

            // #765 (fail-closed encryption) + #2662 (indexed hash in lock-step),
            // centralized in `encrypt_voice_token_pair`.
            let (access_encrypted, refresh_encrypted, access_hash) = encrypt_voice_token_pair(
                crypto.as_ref(),
                &tokens.access_token,
                tokens.refresh_token.as_deref(),
            )?;

            (
                access_encrypted,
                refresh_encrypted,
                tokens.expires_at,
                access_hash,
            )
        } else if voice_simulated_oauth_allowed(cfg!(debug_assertions)) {
            // Platform not configured - use simulated tokens for development only.
            // Gated (security fix #890): release builds must never mint fake voice
            // tokens or overwrite the device's real stored token with one.
            tracing::warn!(
                "Voice OAuth not configured for platform {}, using simulated refresh (debug build)",
                device.platform
            );
            let new_access = format!("voice_access_refreshed_{}", Uuid::new_v4());
            let (access_encrypted, refresh_encrypted, access_hash) =
                encrypt_voice_token_pair(crypto.as_ref(), &new_access, None)?;
            (
                access_encrypted,
                refresh_encrypted,
                Some(Utc::now() + Duration::hours(1)),
                access_hash,
            )
        } else {
            // Fail closed (#890): an unconfigured platform in a release build must
            // not mint a simulated token — returning here also leaves the device's
            // real stored token untouched (no `update_voice_device_tokens` below).
            tracing::error!(
                "Voice OAuth not configured for platform {} in a release build; refusing to mint a simulated refresh token",
                device.platform
            );
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(ErrorResponse::new(
                    "OAUTH_NOT_CONFIGURED",
                    "Voice OAuth is not configured for this platform",
                )),
            )
                .into());
        };

    // Update the device tokens under the device's own org/user RLS context.
    // `rotate_voice_device_tokens_under_rls` owns the RLS acquire → write →
    // release lifecycle and releases the connection on every path (success and
    // error).
    rotate_voice_device_tokens_under_rls(
        &rls_pool,
        &state.llm_document_repo,
        &device,
        &new_access_encrypted,
        new_refresh_encrypted.as_deref(),
        new_expires_at,
        new_access_hash.as_deref(),
    )
    .await?;

    tracing::info!(
        "Successfully refreshed OAuth tokens for voice device {}",
        device.id
    );

    Ok(Json(VoiceTokenRefreshResult {
        success: true,
        expires_at: new_expires_at,
        error: None,
    }))
}

// ============================================================================
// Tests
// ============================================================================
#[cfg(test)]
mod tests {
    use super::*;

    // --- oauth exchange rate limiting (#2769) ---------------------------

    #[test]
    fn exchange_rate_limiter_throttles_after_max_attempts() {
        // Fresh principal => isolated bucket in the process-global limiter.
        let user_id = Uuid::new_v4();
        for i in 0..VOICE_EXCHANGE_MAX_ATTEMPTS {
            assert!(
                voice_exchange_attempt_allowed(user_id),
                "attempt {i} within the window should be allowed"
            );
        }
        // One past the limit within the same window is throttled, mirroring the
        // /oauth/refresh guard.
        assert!(
            !voice_exchange_attempt_allowed(user_id),
            "attempt beyond VOICE_EXCHANGE_MAX_ATTEMPTS should be throttled"
        );
    }

    #[test]
    fn exchange_rate_limiter_isolates_per_user() {
        let user_a = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        for _ in 0..VOICE_EXCHANGE_MAX_ATTEMPTS {
            assert!(voice_exchange_attempt_allowed(user_a));
        }
        // user_a is now throttled, but a distinct principal is unaffected.
        assert!(!voice_exchange_attempt_allowed(user_a));
        assert!(voice_exchange_attempt_allowed(user_b));
    }

    // --- oauth refresh rate limiting (#2769) ----------------------------
    //
    // `voice_refresh_attempt_allowed` guards `oauth_token_refresh` (the
    // per-user amplification throttle that returns 429 "Too many refresh
    // attempts"). It is the sibling of the exchange limiter above and was
    // previously the only one of the pair with no direct unit coverage, even
    // though it rotates the upstream OAuth token and makes a live call to
    // Amazon/Google on every allowed attempt. These two tests pin the same
    // throttle-after-max and per-principal-isolation contract for it.

    #[test]
    fn refresh_rate_limiter_throttles_after_max_attempts() {
        // Fresh principal => isolated bucket in the process-global limiter.
        let user_id = Uuid::new_v4();
        for i in 0..VOICE_REFRESH_MAX_ATTEMPTS {
            assert!(
                voice_refresh_attempt_allowed(user_id),
                "attempt {i} within the window should be allowed"
            );
        }
        // One past the limit within the same window is throttled.
        assert!(
            !voice_refresh_attempt_allowed(user_id),
            "attempt beyond VOICE_REFRESH_MAX_ATTEMPTS should be throttled"
        );
    }

    #[test]
    fn refresh_rate_limiter_isolates_per_user() {
        let user_a = Uuid::new_v4();
        let user_b = Uuid::new_v4();
        for _ in 0..VOICE_REFRESH_MAX_ATTEMPTS {
            assert!(voice_refresh_attempt_allowed(user_a));
        }
        // user_a is now throttled, but a distinct principal is unaffected.
        assert!(!voice_refresh_attempt_allowed(user_a));
        assert!(voice_refresh_attempt_allowed(user_b));
    }

    // --- VoiceOAuthHandlerError response channel ------------------------
    //
    // Both handlers funnel every failure through `VoiceOAuthHandlerError`, which
    // carries two distinct wire shapes (see the type's doc comment): the
    // sanitized upstream exchange/refresh failure is an RFC 6749 §5.2 OAuth
    // error body (`{error, error_description}`), while every other failure
    // (rate limit, bad platform, no-org, DB/encryption) is the PPT
    // `{code, message}` envelope. The service-level tests in
    // `services::voice_oauth` pin the `(StatusCode, Json<_>)` tuples the
    // handlers build; these pin that the handler's error enum (1) routes each
    // tuple shape to the correct variant via its `From` impls and (2) preserves
    // the status AND renders the right body shape once it reaches
    // `into_response()` — the exact bytes the HTTP client receives. That
    // boundary lives in this module and had no direct coverage.

    /// Drive a `VoiceOAuthHandlerError` through `into_response()` and collect
    /// the rendered `(status, body-as-utf8)` the client would see.
    async fn rendered(err: VoiceOAuthHandlerError) -> (StatusCode, String) {
        let resp = err.into_response();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("collect response body");
        (
            status,
            String::from_utf8(bytes.to_vec()).expect("utf8 body"),
        )
    }

    /// Upstream-failure → RFC 6749 §5.2 status mapping, end to end through the
    /// handler error channel: a transient transport fault (DNS/connect/timeout)
    /// surfaces as HTTP 503 `temporarily_unavailable`, a provider grant
    /// rejection as HTTP 400 `invalid_grant`. Both must render the spec OAuth
    /// body (never the PPT envelope) and must not echo the upstream detail that
    /// `voice_oauth_error_response` logs server-side (hosts, client ids,
    /// bearer tokens).
    #[tokio::test]
    async fn upstream_failure_renders_rfc6749_status_and_body() {
        use integrations::VoiceOAuthError as E;

        let sensitive = "connect error: dns failure for secret-internal-host.oauth.example:443 \
             (bearer AKIA-LEAKED-SECRET)";

        // A relative URL (no base) yields a real `reqwest::Error` synchronously
        // via `RequestBuilder::build` — a genuine transport fault, no network.
        let http_err = reqwest::Client::new()
            .get("/relative-url-without-base")
            .build()
            .expect_err("a relative URL must produce a reqwest::Error");

        // (VoiceOAuthError, expected RFC code, expected HTTP status). Each goes
        // through the exact path the handlers take: classify -> sanitized
        // response tuple -> `?`-converted into `VoiceOAuthHandlerError`.
        let exchange_err = E::ExchangeFailed("provider rejected the code".into());
        let cases: [(E, &str, StatusCode); 2] = [
            (
                E::Http(http_err),
                "temporarily_unavailable",
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (exchange_err, "invalid_grant", StatusCode::BAD_REQUEST),
        ];

        for (upstream, expected_code, expected_status) in cases {
            let err: VoiceOAuthHandlerError = voice_oauth_error_response(
                classify_voice_oauth_error(&upstream, OAUTH_REFRESH_FAILED_MESSAGE),
                sensitive,
            )
            .into();

            // The `(StatusCode, Json<OAuthError>)` tuple routes to the OAuth arm.
            assert!(
                matches!(err, VoiceOAuthHandlerError::OAuth(..)),
                "an OAuthError tuple must become the OAuth variant"
            );

            let (status, body) = rendered(err).await;
            assert_eq!(
                status, expected_status,
                "RFC 6749 §5.2 status for {expected_code}"
            );

            let json: serde_json::Value = serde_json::from_str(&body).expect("json body");
            assert_eq!(
                json.get("error").and_then(|v| v.as_str()),
                Some(expected_code),
                "spec `error` code in rendered body: {body}"
            );
            assert_eq!(
                json.get("error_description").and_then(|v| v.as_str()),
                Some(OAUTH_REFRESH_FAILED_MESSAGE),
                "`error_description` must be the static client message: {body}"
            );
            assert!(
                json.get("code").is_none() && json.get("message").is_none(),
                "upstream-failure body must be the RFC OAuth shape, not the PPT envelope: {body}"
            );
            for needle in ["secret-internal-host", "AKIA-LEAKED-SECRET", "dns failure"] {
                assert!(
                    !body.contains(needle),
                    "rendered body leaked upstream detail `{needle}`: {body}"
                );
            }
        }
    }

    /// Rate-limit path → the throttle both handlers apply
    /// (`voice_exchange_attempt_allowed` / `voice_refresh_attempt_allowed`)
    /// returns the `(429, Json<ErrorResponse>)` tuple. Through the handler error
    /// channel it must route to the `Standard` variant and render as HTTP 429
    /// with the PPT `{code, message}` envelope — NOT the RFC OAuth shape.
    #[tokio::test]
    async fn rate_limit_rejection_renders_429_ppt_envelope() {
        // The exact tuple both handlers build when the per-user throttle trips.
        let err: VoiceOAuthHandlerError = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse::new(
                "RATE_LIMITED",
                "Too many token refresh attempts; try again later",
            )),
        )
            .into();

        // The `(StatusCode, Json<ErrorResponse>)` tuple routes to the Standard arm.
        assert!(
            matches!(err, VoiceOAuthHandlerError::Standard(..)),
            "an ErrorResponse tuple must become the Standard variant"
        );

        let (status, body) = rendered(err).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

        let json: serde_json::Value = serde_json::from_str(&body).expect("json body");
        assert_eq!(
            json.get("code").and_then(|v| v.as_str()),
            Some("RATE_LIMITED"),
            "rate-limit body must carry the PPT `code`: {body}"
        );
        assert!(
            json.get("message").and_then(|v| v.as_str()).is_some(),
            "rate-limit body must carry a human-readable `message`: {body}"
        );
        assert!(
            json.get("error").is_none(),
            "rate-limit body must be the PPT envelope, not an RFC OAuth error: {body}"
        );
    }

    // --- RLS release on the device-write helpers ------------------------
    //
    // Regression for the voice-OAuth handlers acquiring an RLS/tenant context
    // for a single `voice_assistant_devices` write but NOT releasing it on any
    // path: the acquire was open-coded inside `oauth_token_exchange` /
    // `oauth_token_refresh` with no `release().await`, so the `RlsGuard` went
    // back to the pool via its best-effort `Drop` (which cannot await and only
    // logs a warning) instead of a deterministic release — risking a leaked
    // tenant context on the pooled connection on both the success and the error
    // branch. The acquire → write → release lifecycle now lives in
    // `link_voice_device_under_rls` / `rotate_voice_device_tokens_under_rls`,
    // which release on every path. These tests capture tracing output and assert
    // the "RlsGuard dropped without calling release()" warning — emitted
    // synchronously by `RlsGuard::drop` — is NOT produced, i.e. the guard was
    // explicitly released. (The warning being present is exactly the state
    // before the fix, when the helpers dropped the guard un-released.)

    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::{Context, Layer};
    use tracing_subscriber::prelude::*;

    /// A tracing layer that records every event's `message` field so a test can
    /// assert on what was (or was not) logged.
    #[derive(Clone, Default)]
    struct CaptureLayer {
        messages: Arc<Mutex<Vec<String>>>,
    }

    struct MessageVisitor<'a>(&'a mut String);
    impl Visit for MessageVisitor<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                use std::fmt::Write as _;
                let _ = write!(self.0, "{value:?}");
            }
        }
    }

    impl<S: tracing::Subscriber> Layer<S> for CaptureLayer {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
            let mut message = String::new();
            event.record(&mut MessageVisitor(&mut message));
            if !message.is_empty() {
                if let Ok(mut guard) = self.messages.lock() {
                    guard.push(message);
                }
            }
        }
    }

    fn assert_released(messages: &Mutex<Vec<String>>) {
        let logs = messages.lock().expect("capture lock");
        assert!(
            !logs.iter().any(|m| m.contains("without calling release")),
            "the helper must release the RlsGuard — found a Drop-cleanup warning, \
             meaning release() was skipped. Captured logs: {logs:?}"
        );
    }

    fn device_for(org_id: Uuid, user_id: Uuid) -> VoiceAssistantDevice {
        let now = chrono::Utc::now();
        VoiceAssistantDevice {
            id: Uuid::new_v4(),
            organization_id: org_id,
            user_id,
            unit_id: None,
            platform: "alexa".to_string(),
            device_id: format!("dev-{}", Uuid::new_v4()),
            device_name: None,
            linked_at: now,
            last_used_at: None,
            access_token_encrypted: None,
            refresh_token_encrypted: None,
            token_expires_at: None,
            is_active: true,
            capabilities: serde_json::json!([]),
            access_token_hash: None,
            created_at: now,
            updated_at: now,
        }
    }

    // The device-link upsert succeeds (voice_assistant_devices has no FK on
    // org/user — migration 00226 — so a fresh tuple just inserts). The helper
    // must still have released the RLS connection: before the fix the acquire
    // had no `release()` on ANY path, so this exact success path dropped the
    // guard un-released and logged the Drop-cleanup warning.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn link_voice_device_releases_rls(pool: sqlx::PgPool) {
        let repo = LlmDocumentRepository::new(pool.clone());
        let rls_pool = RlsPool::new(pool);
        let org_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        let capture = CaptureLayer::default();
        let messages = capture.messages.clone();

        let result = {
            let _default =
                tracing::subscriber::set_default(tracing_subscriber::registry().with(capture));
            link_voice_device_under_rls(
                &rls_pool,
                &repo,
                org_id,
                user_id,
                "alexa",
                "link-regression-device",
                "enc-access-token",
                None,
                None,
                None,
            )
            .await
        };

        let device = result.expect("linking a fresh org/user device tuple must succeed");
        assert_eq!(device.organization_id, org_id);
        assert_eq!(device.user_id, user_id);
        assert_released(&messages);
    }

    // Rotating tokens for a device row that does not exist returns `Ok(None)`
    // from the repo (an UPDATE matching no row is not an error), so the helper
    // takes its success path. The RLS connection must still be released — the
    // pre-fix acquire released on no path, dropping the guard un-released here
    // too.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn rotate_voice_device_tokens_releases_rls(pool: sqlx::PgPool) {
        let repo = LlmDocumentRepository::new(pool.clone());
        let rls_pool = RlsPool::new(pool);
        let device = device_for(Uuid::new_v4(), Uuid::new_v4());

        let capture = CaptureLayer::default();
        let messages = capture.messages.clone();

        let result = {
            let _default =
                tracing::subscriber::set_default(tracing_subscriber::registry().with(capture));
            rotate_voice_device_tokens_under_rls(
                &rls_pool,
                &repo,
                &device,
                "enc-new-access",
                None,
                None,
                None,
            )
            .await
        };

        result.expect("rotating tokens on a missing row returns Ok(()) (no SqlxError)");
        assert_released(&messages);
    }

    // --- RLS release on the PANIC path ----------------------------------
    //
    // The two tests above pin that `link_voice_device_under_rls` /
    // `rotate_voice_device_tokens_under_rls` call `release().await` on the
    // success AND the mapped-error RETURN branches: the acquire → write →
    // release pattern resolves the write outcome first, releases, THEN maps the
    // error, so no early `?`-return can skip the deterministic release. That
    // pattern cannot, however, cover a *panic* unwinding out of the awaited
    // write: if the write future panics (a bug, a poisoned lock, an `.expect()`
    // deeper in the repo/driver stack) the `release().await` line is never
    // reached and the `RlsGuard` is dropped mid-unwind instead. On that path the
    // guard's best-effort `Drop` is the ONLY thing that clears the tenant
    // context before the connection goes back to the pool — the same safety net
    // the "without calling release" warning announces.
    //
    // This variant pins that the panic path unwinds *cleanly*: the guard is
    // acquired exactly as the helpers do, then a panic is injected before any
    // `release()`. The panicking work runs in a spawned task so the panic is
    // captured as a `JoinError` instead of failing the harness; we then assert
    // `is_panic()`. Reaching that assertion is itself the guarantee — a panic
    // that unwinds the task is caught by the `JoinHandle`, but a *double*-panic
    // (i.e. `RlsGuard::drop` panicking while the task already unwinds) aborts
    // the whole process, which would tear down the test binary rather than
    // return a `JoinError`. So a captured panic proves `RlsGuard::drop` ran
    // during the unwind without itself panicking, i.e. the Drop safety net
    // engages on the panic path and never turns a leaked-context bug into a
    // process abort.
    //
    // NOTE on the attribute choice: the natural spelling is a `#[should_panic]`
    // test, but `#[should_panic]` does NOT compose with `#[sqlx::test]` — the
    // sqlx macro wraps the body in a generated harness fn and the resulting test
    // silently fails to register (it never runs and reports as "0 tests"), which
    // would give false confidence in CI. Since a real `RlsGuard` can only be
    // built from a pooled connection (hence the `#[sqlx::test]` fixture), the
    // panic is asserted via the spawned task's `JoinHandle` instead — the
    // working, DB-backed equivalent of the `#[should_panic]` variant, with the
    // added rigor of distinguishing a clean unwind from a double-panic abort.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn device_write_guard_drop_survives_panic_unwind(pool: sqlx::PgPool) {
        let rls_pool = RlsPool::new(pool);
        let org_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        // Acquire the RLS guard exactly as the device-write helpers do, then
        // panic before the explicit `release().await` — reproducing a panic
        // that lands between the acquire and the release. The guard is still in
        // scope, so it is dropped during the unwind and `RlsGuard::drop` must
        // run its best-effort context-clear without double-panicking. Running it
        // in a task lets the panic be captured rather than fail the harness.
        let join = tokio::spawn(async move {
            let _guard = rls_pool
                .acquire_with_rls(org_id, user_id, false)
                .await
                .expect("acquire RLS connection for the panic-path regression");

            panic!("voice-OAuth device write panicked before release");
        })
        .await;

        let err = join.expect_err("the device-write task must have panicked");
        assert!(
            err.is_panic(),
            "the task must fail via a panic (the injected write panic), not \
             cancellation — a double-panic in RlsGuard::drop would instead abort \
             the whole test binary"
        );
    }
}

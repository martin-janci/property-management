//! Portal user routes - separate from Property Management users.
//!
//! Supports SSO with Property Management via OAuth 2.0.
//! GH #1300: handlers use `PortalPrincipal` (portal users have no org membership,
//! so `RequestPrincipal` 403s them); access stays keyed on `principal.user_id`.

use crate::extractors::auth::extract_session_token;
use crate::handlers::users::{
    deliver_password_reset, route_password_reset, ChangePasswordResult, PasswordResetConfirmResult,
    RegistrationResult, ResetRouteOutcome, UserHandler,
};
use crate::services::{delivery_decision, ResetDelivery};
use crate::state::AppState;
use api_core::extractors::PortalPrincipal;
use axum::{
    extract::State,
    routing::{get, post, put},
    Json, Router,
};
use db::models::PortalUser;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

// H7 — `profile_image_url` ends up in `<img src=>` on the frontend; the shared
// `check_optional_image_or_link_url_field` rejects `javascript:`, `data:`,
// `file:` URLs and caps the length.
use crate::util::url::check_optional_image_or_link_url_field;

/// Create users router.
pub fn router() -> Router<AppState> {
    Router::new()
        // Public routes
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/password-reset", post(request_password_reset))
        .route("/password-reset/confirm", post(confirm_password_reset))
        // Authenticated routes
        .route("/logout", post(logout))
        .route("/me", get(get_me))
        .route("/me", put(update_me))
        .route("/me/password", post(change_password))
        // Push tokens + notification preferences (`/me/push-tokens`,
        // `/me/notification-preferences`).
        .merge(super::notification_settings::router())
    // OAuth/SSO routes are handled in sso.rs
}

/// Registration request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct RegisterRequest {
    /// Email address
    pub email: String,
    /// Password (min 8 chars, 1 uppercase, 1 number)
    pub password: String,
    /// Display name
    pub name: String,
}

/// Registration response.
#[derive(Debug, Serialize, ToSchema)]
pub struct RegisterResponse {
    /// Success message
    pub message: String,
    /// User ID
    pub user_id: String,
}

/// Login request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    /// Email address
    pub email: String,
    /// Password
    pub password: String,
}

/// Login response.
#[derive(Debug, Serialize, ToSchema)]
pub struct LoginResponse {
    /// Session token
    pub token: String,
    /// Token expiration (ISO 8601)
    pub expires_at: String,
    /// User info
    pub user: UserInfo,
}

/// User info in responses.
#[derive(Debug, Serialize, ToSchema)]
pub struct UserInfo {
    /// User ID
    pub id: String,
    /// Email
    pub email: String,
    /// Name
    pub name: String,
    /// Profile image URL
    pub profile_image_url: Option<String>,
    /// Is linked to PM account
    pub is_linked_to_pm: bool,
}

impl From<PortalUser> for UserInfo {
    fn from(user: PortalUser) -> Self {
        // A portal account "linked to PM" is one provisioned through PM SSO
        // (`UserService::upsert_sso_user` → `sso_upsert("pm_sso", …)`). Phase 6
        // retired the persistent `pm_user_id` back-pointer, so the
        // `PortalRepository` projection nulls `pm_user_id` on every read and
        // `pm_user_id.is_some()` is dead — it always answered `false`, turning
        // the SSO link into a silent no-op on `GET /users/me`.
        //
        // Authoritative signal (issue #4336): the projection surfaces the
        // persisted PM-SSO link (`users.pm_sso_linked_at`, set by
        // `UnifiedPortalUserRepo::sso_upsert` on the PM-SSO path) as
        // `provider == "pm_sso"`. This is correct even for a pre-existing
        // VERIFIED local-password account that later links via PM SSO — such an
        // account keeps its local password (the SSO-only sentinel is only
        // applied to UNVERIFIED accounts), so the older
        // `password_hash.is_none()` proxy missed it.
        //
        // `password_hash.is_none()` (the `!sso-only-no-password` sentinel) is
        // retained as a defensive fallback for SSO-only accounts, and
        // `pm_user_id` as a forward-compatible fallback should a back-pointer
        // ever be persisted again.
        let is_linked_to_pm =
            user.provider == "pm_sso" || user.pm_user_id.is_some() || user.password_hash.is_none();
        Self {
            id: user.id.to_string(),
            email: user.email,
            name: user.name,
            profile_image_url: user.profile_image_url,
            is_linked_to_pm,
        }
    }
}

/// Update profile request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProfileRequest {
    /// Display name
    pub name: Option<String>,
    /// Profile image URL
    pub profile_image_url: Option<String>,
    /// Locale
    pub locale: Option<String>,
}

/// Register a new portal user.
#[utoipa::path(
    post,
    path = "/api/v1/users/register",
    tag = "Users",
    request_body = RegisterRequest,
    responses(
        // The response is intentionally identical whether or not the email is
        // already registered (same status, body shape, and timing) to avoid
        // account-existence enumeration — mirroring the password-reset flow.
        (status = 201, description = "Registration accepted (or email already in use)",
                       body = RegisterResponse),
        (status = 400, description = "Invalid input")
    )
)]
pub async fn register(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<RegisterRequest>,
) -> Result<(axum::http::StatusCode, Json<RegisterResponse>), (axum::http::StatusCode, String)> {
    // Public + expensive (one Argon2 hash and one `users` row per call):
    // throttle per client IP with the same limiter as login so the endpoint
    // cannot be used for CPU exhaustion or mass account creation.
    enforce_login_rate_limit(
        &state.login_rate_limiters,
        &headers,
        state.inquiry_trusted_proxy_hops,
    )
    .await?;

    // The display name is rendered in emails and agency views; bound it the
    // same way `PUT /users/me` does.
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Name must be between 1 and 100 characters".to_string(),
        ));
    }

    let handler = UserHandler::new(state.portal_repo.clone());
    let result = handler.register(&req.email, &req.password, &req.name).await;
    register_response(result)
}

/// Generic message returned on a successful-looking registration. Shared by
/// the real-success and already-exists paths so the two bodies are identical
/// (account-enumeration defense).
const REGISTER_UNIFORM_MESSAGE: &str =
    "Registration successful. Please check your email to verify your account.";

/// Map a [`RegistrationResult`] onto the HTTP response. Extracted from the
/// handler so the response contract is unit-testable without a live database.
fn register_response(
    result: RegistrationResult,
) -> Result<(axum::http::StatusCode, Json<RegisterResponse>), (axum::http::StatusCode, String)> {
    match result {
        RegistrationResult::Success(user) => {
            tracing::info!(user_id = %user.id, "User registered");
            Ok((
                axum::http::StatusCode::CREATED,
                Json(RegisterResponse {
                    message: REGISTER_UNIFORM_MESSAGE.to_string(),
                    user_id: user.id.to_string(),
                }),
            ))
        }
        RegistrationResult::EmailExists => {
            // Account-enumeration defense: respond exactly as if a new account
            // had been created. We do NOT reveal the existing account's id — a
            // fresh random uuid keeps the body shape identical to a real
            // success while carrying no existence signal. Timing is equalized
            // in `UserHandler::register` (dummy Argon2 hash on this path), so
            // neither status, body, nor latency distinguishes the two cases.
            // Genuine validation errors (400) below are intentionally left
            // distinct: they describe the input, not whether an account exists.
            tracing::info!(
                "Registration attempted for an existing email; returning uniform response"
            );
            Ok((
                axum::http::StatusCode::CREATED,
                Json(RegisterResponse {
                    message: REGISTER_UNIFORM_MESSAGE.to_string(),
                    user_id: Uuid::new_v4().to_string(),
                }),
            ))
        }
        RegistrationResult::InvalidEmail => Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid email format".to_string(),
        )),
        RegistrationResult::WeakPassword(issues) => Err((
            axum::http::StatusCode::BAD_REQUEST,
            format!("Password requirements not met: {}", issues.join(", ")),
        )),
        RegistrationResult::CryptoError(e) => {
            tracing::error!(error = %e, "Registration cryptographic error");
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Registration failed".to_string(),
            ))
        }
        RegistrationResult::DatabaseError(e) => {
            tracing::error!(error = %e, "Registration database error");
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Registration failed".to_string(),
            ))
        }
    }
}

/// Enforce the per-IP portal-login throttle. Returns `Err(429)` once the client
/// has exceeded the quota (`AppState::login_rate_limiters`), so repeated
/// password-guessing / credential-stuffing from one source is answered with
/// HTTP 429 instead of an unbounded stream of credential checks.
///
/// Reuses the existing, already-reviewed rate-limit mechanism rather than
/// inventing a parallel one: the same `TenantRateLimiterSet` the anonymous
/// inquiry/view throttles use, keyed on the same spoof-resistant client-IP hash
/// (`crate::routes::inquiries::client_ip_bucket`).
async fn enforce_login_rate_limit(
    limiters: &api_core::middleware::TenantRateLimiterSet,
    headers: &axum::http::HeaderMap,
    trusted_hops: usize,
) -> Result<(), (axum::http::StatusCode, String)> {
    use api_core::middleware::RateLimitDecision;
    let key = crate::routes::inquiries::client_ip_bucket(headers, trusted_hops);
    match limiters.check(key).await {
        RateLimitDecision::Allow => Ok(()),
        RateLimitDecision::DenyTooManyRequests => {
            tracing::warn!("Portal login rate limit tripped");
            Err((
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Too many attempts. Please try again in a minute.".to_string(),
            ))
        }
    }
}

/// Login with email/password.
#[utoipa::path(
    post,
    path = "/api/v1/users/login",
    tag = "Users",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Login successful", body = LoginResponse),
        (status = 401, description = "Invalid credentials"),
        (status = 429, description = "Too many login attempts")
    )
)]
pub async fn login(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, (axum::http::StatusCode, String)> {
    // Brute-force / credential-stuffing throttle: reject once this client's
    // per-IP quota in the rolling window is exhausted, BEFORE doing any
    // credential work. Keyed per client-IP bucket so one attacker cannot lock
    // out other users.
    enforce_login_rate_limit(
        &state.login_rate_limiters,
        &headers,
        state.inquiry_trusted_proxy_hops,
    )
    .await?;

    let handler = UserHandler::new(state.portal_repo.clone());

    match handler.login(&req.email, &req.password).await {
        Ok(user) => {
            // Create session token
            let token = match state.session_service.create_mobile_session(user.id).await {
                Ok(token) => token,
                Err(e) => {
                    tracing::error!(error = %e, "Failed to create session");
                    return Err((
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        "Login failed".to_string(),
                    ));
                }
            };

            let expires_at = chrono::Utc::now() + crate::state::portal_session_ttl();

            tracing::info!(user_id = %user.id, "User logged in");

            Ok(Json(LoginResponse {
                token,
                expires_at: expires_at.to_rfc3339(),
                user: user.into(),
            }))
        }
        Err(message) => {
            tracing::debug!(
                email_hash = %common::email_log_hash(&req.email),
                "Login failed: {}",
                message
            );
            Err((axum::http::StatusCode::UNAUTHORIZED, message.to_string()))
        }
    }
}

/// Logout (invalidate session).
#[utoipa::path(
    post,
    path = "/api/v1/users/logout",
    tag = "Users",
    responses(
        (status = 204, description = "Logged out"),
        (status = 401, description = "Not authenticated")
    )
)]
pub async fn logout(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    principal: PortalPrincipal,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    // Extract the token from Authorization header or portal_session cookie.
    // Logout is the one place we still need the raw token (to compute the
    // session-row hash for invalidation); PortalPrincipal carries the
    // user id but not the token string.
    if let Some(token) = extract_session_token(&headers) {
        // Invalidate the session
        if let Err(e) = state.session_service.invalidate_session(&token).await {
            tracing::warn!(user_id = %principal.user_id, error = %e, "Failed to invalidate session");
        }
    }

    tracing::info!(user_id = %principal.user_id, "User logged out");

    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Get current user profile.
#[utoipa::path(
    get,
    path = "/api/v1/users/me",
    tag = "Users",
    responses(
        (status = 200, description = "User profile", body = UserInfo),
        (status = 401, description = "Not authenticated")
    )
)]
pub async fn get_me(
    State(state): State<AppState>,
    principal: PortalPrincipal,
) -> Result<Json<UserInfo>, (axum::http::StatusCode, String)> {
    let handler = UserHandler::new(state.portal_repo.clone());

    match handler.get_user(principal.user_id).await {
        Ok(Some(user)) => Ok(Json(user.into())),
        Ok(None) => Err((
            axum::http::StatusCode::NOT_FOUND,
            "User not found".to_string(),
        )),
        Err(e) => {
            tracing::error!(error = %e, user_id = %principal.user_id, "Failed to get user");
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to get profile".to_string(),
            ))
        }
    }
}

/// Update current user profile.
#[utoipa::path(
    put,
    path = "/api/v1/users/me",
    tag = "Users",
    request_body = UpdateProfileRequest,
    responses(
        (status = 200, description = "Profile updated", body = UserInfo),
        (status = 401, description = "Not authenticated"),
        (status = 400, description = "Invalid input")
    )
)]
pub async fn update_me(
    State(state): State<AppState>,
    principal: PortalPrincipal,
    Json(req): Json<UpdateProfileRequest>,
) -> Result<Json<UserInfo>, (axum::http::StatusCode, String)> {
    // Validate name if provided
    if let Some(ref name) = req.name {
        if name.trim().is_empty() {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                "Name cannot be empty".to_string(),
            ));
        }
        if name.chars().count() > 100 {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                "Name must be less than 100 characters".to_string(),
            ));
        }
    }

    // Validate locale if provided
    if let Some(ref locale) = req.locale {
        let valid_locales = ["sk", "cs", "de", "en"];
        if !valid_locales.contains(&locale.as_str()) {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                format!("Locale must be one of: {}", valid_locales.join(", ")),
            ));
        }
    }

    // H7: validate profile image URL — reject `javascript:`, `data:`, `file:`
    // and enforce a length cap. Uses the shared optional-field helper so the
    // accept/skip/reject policy and generic (non-URL-echoing) error message
    // stay identical to the agency-branding image fields.
    check_optional_image_or_link_url_field(&req.profile_image_url, "profile_image_url")?;

    let handler = UserHandler::new(state.portal_repo.clone());

    match handler
        .update_profile(
            principal.user_id,
            req.name,
            req.profile_image_url,
            req.locale,
        )
        .await
    {
        Ok(user) => {
            tracing::info!(user_id = %principal.user_id, "Profile updated");
            Ok(Json(user.into()))
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %principal.user_id, "Failed to update profile");
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update profile".to_string(),
            ))
        }
    }
}

/// Body for `POST /api/v1/users/me/password`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ChangePasswordBody {
    pub current_password: String,
    pub new_password: String,
}

/// Change the signed-in user's password.
///
/// Verifies the current password, stores the new hash and revokes every OTHER
/// session of the account (the caller's own session stays valid). A wrong
/// current password answers `401`, matching what the portal's account page
/// expects.
#[utoipa::path(
    post,
    path = "/api/v1/users/me/password",
    tag = "Users",
    request_body = ChangePasswordBody,
    responses(
        (status = 204, description = "Password changed"),
        (status = 400, description = "Weak new password, or SSO-only account"),
        (status = 401, description = "Not authenticated, or current password incorrect"),
        (status = 429, description = "Too many attempts")
    )
)]
pub async fn change_password(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    principal: PortalPrincipal,
    Json(req): Json<ChangePasswordBody>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    // Current-password guessing with a stolen session + an Argon2 verify per
    // call: same per-IP throttle as login.
    enforce_login_rate_limit(
        &state.login_rate_limiters,
        &headers,
        state.inquiry_trusted_proxy_hops,
    )
    .await?;

    let handler = UserHandler::new(state.portal_repo.clone());
    match handler
        .change_password(principal.user_id, &req.current_password, &req.new_password)
        .await
    {
        Ok(ChangePasswordResult::Success) => {
            let current = extract_session_token(&headers);
            if let Err(e) = state
                .session_service
                .invalidate_other_sessions(principal.user_id, current.as_deref())
                .await
            {
                tracing::error!(
                    user_id = %principal.user_id,
                    error = %e,
                    "Failed to revoke other sessions after password change"
                );
            }
            tracing::info!(user_id = %principal.user_id, "Password changed");
            Ok(axum::http::StatusCode::NO_CONTENT)
        }
        Ok(ChangePasswordResult::WrongCurrentPassword) => Err((
            axum::http::StatusCode::UNAUTHORIZED,
            "Current password is incorrect".to_string(),
        )),
        Ok(ChangePasswordResult::NoLocalPassword) => Err((
            axum::http::StatusCode::BAD_REQUEST,
            "This account signs in with SSO and has no password to change. \
             Use the password reset link to set one."
                .to_string(),
        )),
        Ok(ChangePasswordResult::PasswordTooWeak(issues)) => {
            Err((axum::http::StatusCode::BAD_REQUEST, issues.join("; ")))
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %principal.user_id, "Failed to change password");
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to change password".to_string(),
            ))
        }
    }
}

// ===========================================================================
// Password reset (UC-44.3)
// ===========================================================================

/// Body for `POST /api/v1/users/password-reset`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PasswordResetRequestBody {
    pub email: String,
}

/// Response for the request flow. The body always reads "ok" — the
/// response is intentionally identical regardless of whether the email
/// exists, to avoid letting attackers enumerate accounts.
#[derive(Debug, Serialize, ToSchema)]
pub struct PasswordResetRequestResponse {
    pub message: String,
}

/// Body for `POST /api/v1/users/password-reset/confirm`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PasswordResetConfirmBody {
    pub token: String,
    pub new_password: String,
}

/// Response for the confirm flow.
#[derive(Debug, Serialize, ToSchema)]
pub struct PasswordResetConfirmResponse {
    pub message: String,
}

/// Issue a password-reset token and email the reset link to the user.
///
/// On 200 the endpoint returns the same generic body whether or not the account
/// exists, so callers can't distinguish "user found" from "user not found" by
/// status or timing alone. When a real email transport is configured the reset
/// link is delivered; in development builds it falls back to logging the link so
/// the flow stays testable. If NO transport is configured in a release build the
/// endpoint returns 503 rather than falsely claiming a link was sent.
#[utoipa::path(
    post,
    path = "/api/v1/users/password-reset",
    tag = "Users",
    request_body = PasswordResetRequestBody,
    responses(
        (status = 200, description = "Reset email sent (or user does not exist)",
                       body = PasswordResetRequestResponse),
        (status = 400, description = "Invalid email format"),
        (status = 503, description = "Email transport not configured — reset unavailable")
    )
)]
pub async fn request_password_reset(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<PasswordResetRequestBody>,
) -> Result<Json<PasswordResetRequestResponse>, (axum::http::StatusCode, String)> {
    // Every accepted request for a real account sends an email: without a
    // throttle the endpoint is an email-bombing relay against any registered
    // address. Same per-IP limiter as login.
    enforce_login_rate_limit(
        &state.login_rate_limiters,
        &headers,
        state.inquiry_trusted_proxy_hops,
    )
    .await?;

    if !UserHandler::validate_email(&req.email) {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid email format".to_string(),
        ));
    }

    // Guard: decide how to answer BEFORE issuing a token. The decision uses
    // global server state only (transport configured? dev fallback allowed?),
    // so it never leaks whether the account exists.
    //
    // This closes the prod bug where the endpoint always returned
    // "a reset link has been sent" even though no email transport was wired —
    // the token was persisted, then discarded, and the user was permanently
    // stuck with no way to recover their account.
    let mailer = state.password_reset_mailer.clone();
    match delivery_decision(mailer.is_configured(), cfg!(debug_assertions)) {
        ResetDelivery::Unavailable => {
            // No transport and no dev fallback (release build): refuse rather
            // than lie. Enumeration-safe — the answer does not depend on the
            // email argument.
            tracing::error!(
                "Password reset requested but no email transport is configured; \
                 refusing to falsely claim a link was sent (set SMTP_* to enable)"
            );
            return Err((
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "Password reset is temporarily unavailable. Please contact support.".to_string(),
            ));
        }
        // Send (real transport) and LogFallback (dev) both issue the token and
        // hand it to the mailer; the mailer decides whether it actually leaves
        // the process.
        ResetDelivery::Send | ResetDelivery::LogFallback => {}
    }

    // CWE-208 (timing oracle): the response path does ONLY the shared email
    // lookup — identical work whether or not the email maps to an account. The
    // account-specific side-effects (two token DB writes + the SMTP send) are
    // dispatched OFF the response path via `route_password_reset`, so the HTTP
    // response returns in account-independent wall-clock time. Doing that work
    // inline here is what previously made the found-account path measurably
    // slower, leaking account existence through latency.
    let handler = UserHandler::new(state.portal_repo.clone());
    let outcome = match handler.find_reset_user(&req.email).await {
        Ok(target) => {
            let found = target.is_some();
            // Build the delivery future owning everything it needs so it can be
            // spawned as 'static. For an unknown email it is a no-op that is
            // dropped un-spawned (see `route_password_reset`).
            let reset_repo = state.portal_password_reset_repo.clone();
            let mailer = mailer.clone();
            let email = req.email.clone();
            let deliver = async move {
                if let Some(user) = target {
                    deliver_password_reset(reset_repo, mailer, email, user).await;
                }
            };
            route_password_reset(found, deliver)
        }
        Err(e) => {
            // Lookup itself failed. Still return 200 to avoid leaking the
            // failure mode; nothing was dispatched.
            tracing::error!(error = %e, "Failed to look up account for password reset");
            ResetRouteOutcome::NoAccount
        }
    };

    match outcome {
        ResetRouteOutcome::Dispatched => {
            tracing::debug!(
                email_hash = %common::email_log_hash(&req.email),
                "Password reset delivery dispatched off the response path"
            );
        }
        ResetRouteOutcome::NoAccount => {
            tracing::debug!(
                email_hash = %common::email_log_hash(&req.email),
                "Password reset requested for unknown email"
            );
        }
    }

    Ok(Json(PasswordResetRequestResponse {
        message: "If an account exists for this email, a reset link has been sent.".to_string(),
    }))
}

/// Verify a reset token and update the password.
#[utoipa::path(
    post,
    path = "/api/v1/users/password-reset/confirm",
    tag = "Users",
    request_body = PasswordResetConfirmBody,
    responses(
        (status = 200, description = "Password updated", body = PasswordResetConfirmResponse),
        (status = 400, description = "Invalid token, expired token, or weak password")
    )
)]
pub async fn confirm_password_reset(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<PasswordResetConfirmBody>,
) -> Result<Json<PasswordResetConfirmResponse>, (axum::http::StatusCode, String)> {
    // Token guessing + an Argon2 hash per accepted call: throttle per IP.
    enforce_login_rate_limit(
        &state.login_rate_limiters,
        &headers,
        state.inquiry_trusted_proxy_hops,
    )
    .await?;

    if req.token.trim().is_empty() {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "token is required".to_string(),
        ));
    }

    let handler = UserHandler::new(state.portal_repo.clone());
    match handler
        .confirm_password_reset(
            &state.portal_password_reset_repo,
            &req.token,
            &req.new_password,
        )
        .await
    {
        Ok(PasswordResetConfirmResult::Success) => Ok(Json(PasswordResetConfirmResponse {
            message: "Password updated successfully".to_string(),
        })),
        Ok(PasswordResetConfirmResult::InvalidToken) => Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Invalid or already-used reset token".to_string(),
        )),
        Ok(PasswordResetConfirmResult::Expired) => Err((
            axum::http::StatusCode::BAD_REQUEST,
            "Reset token has expired — request a new one".to_string(),
        )),
        Ok(PasswordResetConfirmResult::PasswordTooWeak(issues)) => {
            Err((axum::http::StatusCode::BAD_REQUEST, issues.join("; ")))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to confirm password reset");
            Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reset password".to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod register_enumeration_tests {
    use super::*;
    use axum::http::StatusCode;

    /// Account-enumeration regression (code-review finding
    /// `reality-server-register-account-enumeration`): attempting to register
    /// an email that already exists MUST be indistinguishable from a brand-new
    /// registration. The leak was a `409 CONFLICT` + "An account with this
    /// email already exists" body — a textbook enumeration oracle the frontend
    /// surfaced directly as "email taken".
    #[test]
    fn email_exists_is_indistinguishable_from_success() {
        let (status, body) = register_response(RegistrationResult::EmailExists)
            .expect("EmailExists must map to a 2xx uniform response, not an error");
        assert_eq!(
            status,
            StatusCode::CREATED,
            "existing-email must mirror the created status, not leak 409"
        );
        assert_eq!(
            body.0.message, REGISTER_UNIFORM_MESSAGE,
            "existing-email must return the generic success message"
        );
        // A well-formed random uuid keeps the body shape identical to a real
        // success without leaking the existing account's id.
        assert!(
            uuid::Uuid::parse_str(&body.0.user_id).is_ok(),
            "user_id must be a well-formed uuid"
        );
    }

    /// Validation errors describe the *input*, not whether an account exists,
    /// so they are deliberately NOT collapsed into the uniform response.
    #[test]
    fn validation_errors_are_preserved() {
        let (status, _) = register_response(RegistrationResult::InvalidEmail).unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) =
            register_response(RegistrationResult::WeakPassword(vec!["too short".into()]))
                .unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}

#[cfg(test)]
mod login_rate_limit_tests {
    use super::*;
    use api_core::middleware::TenantRateLimiterSet;
    use axum::http::{HeaderMap, StatusCode};

    /// Rate-limit regression (code-review finding
    /// `reality-server-users-login-no-rate-limit`): the portal login endpoint
    /// MUST throttle repeated attempts from one client so an attacker cannot run
    /// unbounded password-guessing / credential-stuffing against the portal user
    /// population. Before the fix the endpoint enforced nothing and happily
    /// accepted an unlimited stream of email/password attempts from a single
    /// source; `enforce_login_rate_limit` now denies with HTTP 429 once the
    /// per-IP quota in the rolling window is exceeded. This is genuinely red
    /// before the fix (no enforcement path existed) and green after.
    #[tokio::test]
    async fn login_enforcement_blocks_after_quota() {
        // Low quota so the governor burst is exhausted quickly and
        // deterministically (mirrors the inquiry/view throttle tests).
        let limiters = TenantRateLimiterSet::with_default(5);
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "198.51.100.23".parse().unwrap());

        let mut allowed = 0u32;
        let mut blocked = 0u32;
        for _ in 0..50 {
            match enforce_login_rate_limit(&limiters, &headers, 1).await {
                Ok(()) => allowed += 1,
                Err((status, _)) => {
                    assert_eq!(
                        status,
                        StatusCode::TOO_MANY_REQUESTS,
                        "login throttle must reject with HTTP 429"
                    );
                    blocked += 1;
                }
            }
        }
        assert!(
            allowed > 0,
            "early attempts within the quota must be allowed"
        );
        assert!(
            blocked > 0,
            "a flood of login attempts from one IP must eventually be blocked \
             (regression guard: with no throttle the endpoint never blocks)"
        );
    }

    /// Distinct clients must not share a budget: one IP exhausting its quota
    /// cannot lock out another IP's logins (keying is per client-IP bucket).
    #[tokio::test]
    async fn login_throttle_is_per_client() {
        let limiters = TenantRateLimiterSet::with_default(3);
        let mut a = HeaderMap::new();
        a.insert("x-forwarded-for", "203.0.113.4".parse().unwrap());
        // Exhaust client A's budget.
        for _ in 0..50 {
            let _ = enforce_login_rate_limit(&limiters, &a, 1).await;
        }
        assert!(
            enforce_login_rate_limit(&limiters, &a, 1).await.is_err(),
            "client A must be blocked after exhausting its quota"
        );
        // A different source IP still gets a fresh budget.
        let mut b = HeaderMap::new();
        b.insert("x-forwarded-for", "203.0.113.200".parse().unwrap());
        assert!(
            enforce_login_rate_limit(&limiters, &b, 1).await.is_ok(),
            "a different client must not inherit A's exhausted budget"
        );
    }
}

#[cfg(test)]
mod linked_to_pm_tests {
    //! Regression for code-review finding
    //! `reality-server-link-pm-account-noop`: the PM-account link was a no-op.
    //!
    //! A portal account provisioned through PM SSO (`UserService::upsert_sso_user`
    //! → `UnifiedPortalUserRepo::sso_upsert("pm_sso", …)`) IS linked to a PM
    //! account, but `UserInfo::is_linked_to_pm` always reported `false`:
    //! it was derived from `PortalUser::pm_user_id`, and the `PortalRepository`
    //! projection hardcodes `NULL::uuid AS pm_user_id` on every read (Phase 6
    //! retired the persistent back-pointer). So the link the SSO upsert performs
    //! was never reflected on `GET /users/me` — a silent no-op.
    //!
    //! The live signal that survives Phase 6 is the SSO-only marker: such
    //! accounts carry no local password (the `!sso-only-no-password` sentinel,
    //! surfaced by the projection as `password_hash == None`). PM SSO is the
    //! portal's only SSO provider, so SSO-only ⟺ linked to PM. These tests pin
    //! that `UserInfo::from` reports the link; the first FAILS against the
    //! pre-fix `pm_user_id.is_some()` derivation (always `false`).
    use super::{PortalUser, UserInfo};
    use chrono::Utc;
    use uuid::Uuid;

    fn portal_user(password_hash: Option<String>, pm_user_id: Option<Uuid>) -> PortalUser {
        let now = Utc::now();
        PortalUser {
            id: Uuid::new_v4(),
            email: "resident@example.sk".to_string(),
            name: "Resident".to_string(),
            password_hash,
            pm_user_id,
            provider: "local".to_string(),
            email_verified: true,
            profile_image_url: None,
            locale: "sk".to_string(),
            created_at: now,
            updated_at: now,
        }
    }

    /// An SSO-only account (no local password) is PM-linked. This FAILS against
    /// the pre-fix derivation, which ignored the SSO marker and always returned
    /// `false` because the projection nulls `pm_user_id`.
    #[test]
    fn sso_only_account_is_reported_as_linked_to_pm() {
        let info: UserInfo = portal_user(None, None).into();
        assert!(
            info.is_linked_to_pm,
            "an SSO-provisioned (no-local-password) portal account must report is_linked_to_pm=true"
        );
    }

    /// A plain email/password account is NOT linked to PM.
    #[test]
    fn local_password_account_is_not_linked_to_pm() {
        let info: UserInfo = portal_user(Some("$argon2id$…".to_string()), None).into();
        assert!(
            !info.is_linked_to_pm,
            "a local email/password account must report is_linked_to_pm=false"
        );
    }

    /// Regression for #4336 (follow-up to #4328): a pre-existing VERIFIED
    /// local-password account that later links via PM SSO. `sso_upsert` only
    /// swaps a local password for the SSO-only sentinel when the matched
    /// account is UNVERIFIED, so a verified account keeps its local password —
    /// `password_hash.is_none()` is `false` — yet it IS linked to PM. The
    /// projection surfaces that link via `provider == "pm_sso"` (backed by the
    /// persisted `users.pm_sso_linked_at` marker). This FAILS against the
    /// pre-#4336 derivation (`pm_user_id.is_some() || password_hash.is_none()`),
    /// which dropped such accounts to `is_linked_to_pm=false`.
    #[test]
    fn verified_local_then_pm_sso_account_is_reported_as_linked_to_pm() {
        let mut user = portal_user(Some("$argon2id$…".to_string()), None);
        user.provider = "pm_sso".to_string();
        let info: UserInfo = user.into();
        assert!(
            info.is_linked_to_pm,
            "a verified local account that later linked via PM SSO (provider=pm_sso, local password retained) must report is_linked_to_pm=true"
        );
    }
}

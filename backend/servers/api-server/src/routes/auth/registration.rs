//! Registration & email-verification routes.
//!
//! Split out of `routes::auth` as a mechanical, behavior-preserving refactor
//! (Story 1.1). Shared helpers (rate limiting, `AuthService`, token/cookie
//! utilities), models, and Axum/serde/utoipa imports resolve via `use super::*`
//! against the parent `auth` module — a child module can see its parent's
//! private items, so no helper visibility had to change.

use super::*;
// ==================== Register (Story 1.1) ====================

/// Register request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct RegisterRequest {
    /// Email address
    pub email: String,
    /// Password (min 8 characters, 1 uppercase, 1 number)
    pub password: String,
    /// Display name
    pub name: String,
    /// Phone number (optional)
    pub phone: Option<String>,
    /// Preferred locale (sk, cs, de, en)
    pub locale: Option<String>,
}

/// Register response.
///
/// Intentionally generic and identical for both a fresh registration and an
/// attempt to register an already-existing email (#956). It carries no
/// account-specific data (notably no user id), so the response cannot be used
/// to enumerate registered accounts.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegisterResponse {
    /// Generic success message
    pub message: String,
}

/// Generic, account-agnostic message returned by `register` regardless of
/// whether the email was already registered. Keeps the success and
/// already-exists paths byte-for-byte identical (#956).
const REGISTER_GENERIC_MESSAGE: &str = "Check your email to verify your account";

/// Decide whether registration may proceed given the platform-wide
/// `platform.signup_enabled` toggle (platform-admin settings, migration 00229).
///
/// The toggle is an operator-controlled kill switch for public sign-up: it is
/// persisted and surfaced to operators via `GET`/`PATCH
/// /api/v1/platform-admin/settings`, but the `register` handler historically
/// never consulted it, so disabling sign-up had no effect — an unenforced
/// feature toggle. This gate makes the toggle authoritative:
///
/// * `Ok(true)`  — sign-up enabled, proceed.
/// * `Ok(false)` — sign-up disabled, refuse with `403 SIGNUP_DISABLED`.
/// * `Err(_)`    — the toggle could not be read. **Fail closed** (surface a
///   500) rather than defaulting to "enabled": a transient DB error must not
///   silently re-open registration an operator intended to keep shut.
fn signup_gate(result: Result<bool, sqlx::Error>) -> Result<(), AuthError> {
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(err_response(
            StatusCode::FORBIDDEN,
            "SIGNUP_DISABLED",
            "Public sign-up is currently disabled",
        )),
        Err(e) => {
            tracing::error!(error = %e, "Failed to read platform signup setting");
            Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "Failed to process registration",
            ))
        }
    }
}

/// Register endpoint.
#[utoipa::path(
    post,
    path = "/api/v1/auth/register",
    tag = "Authentication",
    request_body = RegisterRequest,
    responses(
        // A 201 with a generic body is returned whether or not the email is
        // already registered, to avoid account enumeration (#956).
        (status = 201, description = "Registration accepted", body = RegisterResponse),
        (status = 400, description = "Invalid input", body = ErrorResponse)
    )
)]
pub async fn register(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> Result<impl IntoResponse, AuthError> {
    // Enforce the platform-wide public sign-up toggle before doing any work.
    // Operators can disable public registration from the platform-admin
    // settings (`platform.signup_enabled`); until now the flag was stored and
    // shown to operators but never checked here, so registration proceeded
    // regardless. Fail closed if the setting can't be read (see `signup_gate`).
    signup_gate(
        state
            .platform_admin_repo
            .get_platform_settings()
            .await
            .map(|s| s.signup_enabled),
    )?;

    // Validate email format
    if !AuthService::validate_email(&req.email) {
        return Err(err_response(
            StatusCode::BAD_REQUEST,
            "INVALID_EMAIL",
            "Invalid email format",
        ));
    }

    // Validate password requirements
    if let Err(errors) = AuthService::validate_password(&req.password) {
        let details: Vec<ValidationError> = errors
            .into_iter()
            .map(|msg| ValidationError {
                field: "password".to_string(),
                message: msg.clone(),
                code: "INVALID_PASSWORD".to_string(),
            })
            .collect();
        return Err((
            StatusCode::BAD_REQUEST,
            Json(
                ErrorResponse::new("VALIDATION_ERROR", "Password does not meet requirements")
                    .with_details(details),
            ),
        ));
    }

    // Validate name is not empty
    if req.name.trim().is_empty() {
        return Err(err_response(
            StatusCode::BAD_REQUEST,
            "INVALID_NAME",
            "Name cannot be empty",
        ));
    }

    // Check if email already exists. We must NOT signal this back to the
    // caller (no 409 / EMAIL_EXISTS) — a distinct response for an existing
    // address is an account-enumeration oracle. Instead we short-circuit with
    // the exact same generic 201 a fresh registration returns, and notify the
    // real account holder out-of-band (logged here; an out-of-band "someone
    // tried to register with your email" notification is a future enhancement).
    match state.user_repo.email_exists(&req.email).await {
        Ok(true) => {
            tracing::info!(
                email_hash = %common::email_log_hash(&req.email),
                "Registration attempted for an already-registered email; returning generic response"
            );
            return Ok((
                StatusCode::CREATED,
                Json(RegisterResponse {
                    message: REGISTER_GENERIC_MESSAGE.to_string(),
                }),
            ));
        }
        Ok(false) => {}
        Err(e) => {
            tracing::error!(error = %e, "Database error checking email");
            return Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "Failed to check email",
            ));
        }
    }

    // Hash password
    let password_hash = match state
        .auth_service
        .hash_password_async(req.password.clone())
        .await
    {
        Ok(hash) => hash,
        Err(e) => {
            tracing::error!(error = %e, "Failed to hash password");
            return Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "Failed to process password",
            ));
        }
    };

    // Determine locale from request or default to English
    let locale = req
        .locale
        .as_ref()
        .map(|l| Locale::parse(l))
        .unwrap_or(Locale::English);

    // Create user
    let create_user = CreateUser {
        email: req.email.clone(),
        password_hash,
        name: req.name.clone(),
        phone: req.phone.clone(),
        locale: locale.clone(),
    };

    let user = match state.user_repo.create(create_user).await {
        Ok(user) => user,
        Err(e) => {
            tracing::error!(
                error = %e,
                email_hash = %common::email_log_hash(&req.email),
                "Failed to create user"
            );
            return Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "Failed to create account",
            ));
        }
    };

    // Generate verification token
    let token = state.auth_service.generate_token().map_err(|_| {
        err_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "TOKEN_GENERATION_FAILED",
            "Failed to generate verification token",
        )
    })?;
    let token_hash = state.auth_service.hash_token(&token);

    // Store verification token
    if let Err(e) = state
        .user_repo
        .create_verification_token(user.id, &token_hash)
        .await
    {
        tracing::error!(error = %e, user_id = %user.id, "Failed to create verification token");
        // Continue anyway - user can request resend
    }

    // Send verification email
    if let Err(e) = state
        .email_service
        .send_verification_email(&user.email, &user.name, &token, &locale)
        .await
    {
        tracing::error!(error = %e, user_id = %user.id, "Failed to send verification email");
        // Continue anyway - user can request resend
    }

    tracing::info!(
        user_id = %user.id,
        "User registered successfully"
    );

    Ok((
        StatusCode::CREATED,
        Json(RegisterResponse {
            message: REGISTER_GENERIC_MESSAGE.to_string(),
        }),
    ))
}

// ==================== Verify Email (Story 1.1) ====================

/// Verify email query parameters.
#[derive(Debug, Deserialize, ToSchema)]
pub struct VerifyEmailQuery {
    /// Verification token from email
    pub token: String,
}

/// Verify email response.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VerifyEmailResponse {
    /// Success message
    pub message: String,
}

/// Verify email endpoint.
#[utoipa::path(
    get,
    path = "/api/v1/auth/verify-email",
    tag = "Authentication",
    params(
        ("token" = String, Query, description = "Email verification token")
    ),
    responses(
        (status = 200, description = "Email verified", body = VerifyEmailResponse),
        (status = 400, description = "Invalid or expired token", body = ErrorResponse)
    )
)]
pub async fn verify_email(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<VerifyEmailQuery>,
) -> Result<Json<VerifyEmailResponse>, AuthError> {
    // Hash the token to look it up
    let token_hash = state.auth_service.hash_token(&query.token);

    // Find the token
    let verification_token = match state.user_repo.find_verification_token(&token_hash).await {
        Ok(Some(token)) => token,
        Ok(None) => {
            return Err(err_response(
                StatusCode::BAD_REQUEST,
                "INVALID_TOKEN",
                "This verification link is invalid or has already been used",
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, "Database error finding verification token");
            return Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "Failed to verify token",
            ));
        }
    };

    // Check if token is expired
    if verification_token.is_expired() {
        return Err(err_response(
            StatusCode::BAD_REQUEST,
            "TOKEN_EXPIRED",
            "This verification link has expired. Please request a new one.",
        ));
    }

    // Atomically consume the token. `use_verification_token` performs a
    // conditional UPDATE and reports whether *this* request actually consumed
    // the row, so a token that a concurrent request already consumed is
    // rejected here instead of driving a second verification (see
    // `consumption_outcome`).
    consumption_outcome(
        state
            .user_repo
            .use_verification_token(verification_token.id)
            .await,
    )?;

    // Verify the user's email
    match state
        .user_repo
        .verify_email(verification_token.user_id)
        .await
    {
        Ok(Some(user)) => {
            tracing::info!(user_id = %user.id, "Email verified");
            Ok(Json(VerifyEmailResponse {
                message: "Your email has been verified. You can now log in.".to_string(),
            }))
        }
        Ok(None) => Err(err_response(
            StatusCode::BAD_REQUEST,
            "USER_NOT_FOUND",
            "User account not found or already verified",
        )),
        Err(e) => {
            tracing::error!(error = %e, "Failed to verify email");
            Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "Failed to verify email",
            ))
        }
    }
}

/// Decide how the verify-email handler reacts to the result of atomically
/// consuming a verification token.
///
/// `use_verification_token` performs a *conditional* UPDATE
/// (`... WHERE id = $1 AND used_at IS NULL`) and reports whether it actually
/// consumed the row. Reading the token's `used_at` and then consuming it in a
/// separate statement is a check-then-act race: two concurrent requests can
/// both observe the token as unused before either marks it used. The
/// conditional UPDATE is the atomic gate — exactly one concurrent caller sees
/// `Ok(true)`; every other sees `Ok(false)` and MUST be rejected rather than
/// allowed to proceed as if it had consumed the token, otherwise a single
/// token could drive email verification more than once. A DB error must
/// likewise abort (propagated as a 500) rather than be swallowed — matching
/// the error convention of the surrounding handlers.
fn consumption_outcome(result: Result<bool, sqlx::Error>) -> Result<(), AuthError> {
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(err_response(
            StatusCode::BAD_REQUEST,
            "INVALID_TOKEN",
            "This verification link is invalid or has already been used",
        )),
        Err(e) => {
            tracing::error!(error = %e, "Failed to mark verification token as used");
            Err(err_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DATABASE_ERROR",
                "Failed to verify email",
            ))
        }
    }
}

// ==================== Resend Verification (Story 1.1) ====================

/// Decide how the resend-verification handler reacts to the result of
/// invalidating a user's outstanding email-verification tokens.
///
/// Issuing a fresh verification token while a previous one remains valid widens
/// the window in which a stale link can be used, so a DB failure while
/// invalidating the old tokens must be surfaced (propagated as a 500) rather
/// than swallowed — matching the error convention of the surrounding handlers.
fn invalidation_outcome(result: Result<u64, sqlx::Error>) -> Result<(), AuthError> {
    result.map(|_| ()).map_err(|e| {
        tracing::error!(error = %e, "Failed to invalidate old verification tokens");
        err_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DATABASE_ERROR",
            "Failed to resend verification email",
        )
    })
}

/// Resend verification request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ResendVerificationRequest {
    /// Email address
    pub email: String,
}

/// Resend verification response.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResendVerificationResponse {
    /// Success message
    pub message: String,
}

/// Resend verification email endpoint.
#[utoipa::path(
    post,
    path = "/api/v1/auth/resend-verification",
    tag = "Authentication",
    request_body = ResendVerificationRequest,
    responses(
        (status = 200, description = "Verification email sent (if account exists)", body = ResendVerificationResponse),
        (status = 429, description = "Too many requests for this email", body = ErrorResponse),
    )
)]
pub async fn resend_verification(
    State(state): State<AppState>,
    Json(req): Json<ResendVerificationRequest>,
) -> Result<Json<ResendVerificationResponse>, AuthError> {
    // Throttle per email before doing any work: this endpoint sends an email
    // and rotates the recipient's verification token on every call, so it is a
    // mailbomb / token-clobber surface (see limiter docs above).
    if !resend_verification_rate_allowed(&req.email) {
        tracing::warn!(
            email_hash = %common::email_log_hash(&req.email),
            "resend-verification blocked due to rate limiting"
        );
        return Err(email_dispatch_rate_limited());
    }

    // Always return success to prevent email enumeration
    let response = ResendVerificationResponse {
        message:
            "If an unverified account exists with this email, a verification link has been sent."
                .to_string(),
    };

    // Try to find user and send email
    match state.user_repo.find_by_email(&req.email).await {
        Ok(Some(user)) if user.status == "pending" => {
            // Invalidate old verification tokens before issuing a new one. A
            // failure here must not be swallowed: proceeding would issue a
            // fresh token while leaving the prior token(s) valid.
            invalidation_outcome(state.user_repo.invalidate_user_tokens(user.id).await)?;

            // Generate new token
            let token = state.auth_service.generate_token().map_err(|_| {
                err_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "TOKEN_GENERATION_FAILED",
                    "Failed to generate verification token",
                )
            })?;
            let token_hash = state.auth_service.hash_token(&token);

            // Store new token
            if let Err(e) = state
                .user_repo
                .create_verification_token(user.id, &token_hash)
                .await
            {
                tracing::error!(error = %e, user_id = %user.id, "Failed to create verification token");
                return Ok(Json(response));
            }

            // Send email
            if let Err(e) = state
                .email_service
                .send_verification_email(&user.email, &user.name, &token, &user.locale_enum())
                .await
            {
                tracing::error!(error = %e, user_id = %user.id, "Failed to send verification email");
            }

            tracing::info!(user_id = %user.id, "Resent verification email");
        }
        _ => {
            // User not found or already verified - don't reveal this
            tracing::debug!(
                email_hash = %common::email_log_hash(&req.email),
                "Resend verification request for non-pending account"
            );
        }
    }

    Ok(Json(response))
}

#[cfg(test)]
mod resend_verification_token_tests {
    use super::invalidation_outcome;
    use axum::http::StatusCode;

    /// Regression: a DB failure while invalidating a user's existing
    /// email-verification tokens must NOT be silently swallowed. Before the
    /// fix the handler did `let _ = state.user_repo.invalidate_user_tokens(..)`,
    /// so a failed invalidation left the prior verification token(s) valid
    /// while a brand-new token was issued (security issue: old verification
    /// tokens must be invalidated when a new one is issued). The invalidation
    /// outcome must surface as an error so the handler aborts instead of
    /// proceeding as if invalidation succeeded.
    #[test]
    fn invalidation_db_error_is_surfaced_not_swallowed() {
        let outcome = invalidation_outcome(Err(sqlx::Error::PoolClosed));
        assert!(
            outcome.is_err(),
            "a DB failure while invalidating old verification tokens must be surfaced, not swallowed"
        );
        let (status, _) = outcome.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// A successful invalidation lets the handler proceed to issue the new token.
    #[test]
    fn invalidation_success_proceeds() {
        assert!(invalidation_outcome(Ok(2)).is_ok());
    }
}

#[cfg(test)]
mod verify_email_consumption_tests {
    use super::consumption_outcome;
    use axum::http::StatusCode;

    /// Regression: the verify-email handler consumes the token with a
    /// conditional UPDATE (`... WHERE id = $1 AND used_at IS NULL`) whose
    /// boolean result says whether *this* request won the race to mark it
    /// used. Before the fix the handler ignored that result and proceeded
    /// regardless, so a token that a concurrent request had already consumed
    /// (`Ok(false)`) could still drive a verification — a check-then-act race
    /// letting one token be used more than once. A lost race must be rejected
    /// as an already-used token.
    #[test]
    fn already_consumed_token_is_rejected() {
        let outcome = consumption_outcome(Ok(false));
        assert!(
            outcome.is_err(),
            "losing the atomic consume race (Ok(false)) must reject the token, not proceed"
        );
        let (status, _) = outcome.unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    /// Winning the atomic consume (`Ok(true)`) lets the handler proceed to
    /// mark the user's email verified.
    #[test]
    fn freshly_consumed_token_proceeds() {
        assert!(consumption_outcome(Ok(true)).is_ok());
    }

    /// A DB failure while consuming the token must surface as a 500, not be
    /// swallowed and treated as a successful consume.
    #[test]
    fn consume_db_error_is_surfaced_not_swallowed() {
        let outcome = consumption_outcome(Err(sqlx::Error::PoolClosed));
        assert!(
            outcome.is_err(),
            "a DB failure while consuming the token must be surfaced, not swallowed"
        );
        let (status, _) = outcome.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}

#[cfg(test)]
mod signup_gate_tests {
    use super::signup_gate;
    use axum::http::StatusCode;

    /// Regression: the platform-wide `platform.signup_enabled` toggle was
    /// stored and surfaced to operators via the platform-admin settings API
    /// (`GET`/`PATCH /api/v1/platform-admin/settings`) but never *enforced* —
    /// the `register` handler created accounts regardless, so an operator who
    /// disabled public sign-up still had open registration (an unenforced
    /// feature toggle). When the toggle resolves to `false`, registration MUST
    /// be refused with a 403.
    #[test]
    fn disabled_signup_is_rejected() {
        let outcome = signup_gate(Ok(false));
        assert!(
            outcome.is_err(),
            "registration must be refused when platform.signup_enabled is false"
        );
        let (status, _) = outcome.unwrap_err();
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    /// With public sign-up enabled the handler proceeds as before.
    #[test]
    fn enabled_signup_proceeds() {
        assert!(signup_gate(Ok(true)).is_ok());
    }

    /// A DB failure while reading the toggle must fail closed (surface a 500),
    /// not silently treat sign-up as enabled.
    #[test]
    fn signup_setting_db_error_is_surfaced_not_swallowed() {
        let outcome = signup_gate(Err(sqlx::Error::PoolClosed));
        assert!(
            outcome.is_err(),
            "a DB failure reading the signup toggle must be surfaced, not treated as enabled"
        );
        let (status, _) = outcome.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}

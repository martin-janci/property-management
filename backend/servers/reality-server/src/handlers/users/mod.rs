//! User handlers - portal user management.
//!
//! Implements user registration and OAuth 2.0 SSO with Property Management.
//! (The portal↔PM account-link concept was retired in Phase 6 — SSO upserts
//! the unified user directly — so there is no separate link endpoint.)

use chrono::{Duration, Utc};
use db::models::user::Locale;
use db::models::{CreatePortalPasswordResetToken, PortalUser};
use db::repositories::{
    PortalPasswordResetRepository, PortalRepository, UnifiedPortalError, UnifiedPortalUserRepo,
    UpdateProfile,
};
use rand::TryRng;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// How long a freshly-issued reset token is valid before it must be rotated.
const PASSWORD_RESET_TTL_MINUTES: i64 = 30;

/// Minimum interval between two password-reset emails for the same account.
const PASSWORD_RESET_COOLDOWN_SECONDS: i64 = 120;

/// The minimal user identity the password-reset delivery task needs.
///
/// Produced by [`UserHandler::find_reset_user`] on the HTTP response path and
/// then moved into the spawned [`deliver_password_reset`] task. It carries
/// only what the email render + token write require — no password hash, no
/// provider — so the heavy, account-specific work can run off the response
/// path without a second lookup.
#[derive(Debug, Clone)]
pub struct ResetUser {
    pub id: Uuid,
    pub name: String,
    pub locale: String,
}

/// Outcome of routing a password-reset request, independent of HTTP.
///
/// Returned by [`route_password_reset`]. It records whether the request
/// matched an account (and thus dispatched delivery) purely for internal
/// logging — the HTTP response is identical in both cases, by design, so the
/// client can never tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetRouteOutcome {
    /// The email matched an account; token-issue + email were spawned OFF the
    /// response path.
    Dispatched,
    /// No account matched; nothing was dispatched.
    NoAccount,
}

/// Outcome of [`UserHandler::change_password`].
#[derive(Debug)]
pub enum ChangePasswordResult {
    /// Password replaced.
    Success,
    /// The supplied current password does not match.
    WrongCurrentPassword,
    /// The account signs in through SSO only and has no local password.
    NoLocalPassword,
    /// The new password fails the strength rules.
    PasswordTooWeak(Vec<String>),
}

/// Outcome of a confirm-reset request.
#[derive(Debug)]
pub enum PasswordResetConfirmResult {
    Success,
    InvalidToken,
    Expired,
    PasswordTooWeak(Vec<String>),
}

/// User registration result.
#[derive(Debug)]
pub enum RegistrationResult {
    /// User successfully registered
    Success(PortalUser),
    /// Email already exists
    EmailExists,
    /// Invalid email format
    InvalidEmail,
    /// Password too weak
    WeakPassword(Vec<String>),
    /// Cryptographic operation failed (e.g., password hashing)
    CryptoError(String),
    /// Database error
    DatabaseError(String),
}

/// OAuth SSO result.
#[derive(Debug)]
pub enum SsoResult {
    /// User logged in successfully (existing user)
    LoggedIn(PortalUser),
    /// New user created via SSO
    Created(PortalUser),
    /// SSO token/credentials invalid
    InvalidCredentials,
    /// SSO provider error
    ProviderError(String),
}

/// User service for handling user-related business logic.
///
/// N1 (Phase 2.5): every write path goes through [`UnifiedPortalUserRepo`]
/// so `users` (the source of truth) and `portal_users` (back-compat) stay
/// in sync transactionally. Reads keep using [`PortalRepository`] —
/// dual-write means the portal_users row reflects the latest state.
#[derive(Clone)]
pub struct UserHandler {
    repo: PortalRepository,
    unified: UnifiedPortalUserRepo,
}

impl UserHandler {
    /// Create a new UserHandler.
    pub fn new(repo: PortalRepository) -> Self {
        // The unified repo borrows the same DbPool. We get it back from the
        // portal repo so call-sites don't have to thread a second handle.
        let unified = UnifiedPortalUserRepo::new(repo.pool().clone());
        Self { repo, unified }
    }

    /// Validate email format.
    pub fn validate_email(email: &str) -> bool {
        // Basic email validation
        let email = email.trim().to_lowercase();
        if email.is_empty() || email.len() > 254 {
            return false;
        }

        // Check for @ and at least one dot after @
        if let Some(at_pos) = email.find('@') {
            let domain = &email[at_pos + 1..];
            !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        } else {
            false
        }
    }

    /// Validate password strength.
    /// Returns Ok(()) if valid, Err with list of issues if invalid.
    pub fn validate_password(password: &str) -> Result<(), Vec<String>> {
        let mut issues = Vec::new();

        if password.chars().count() < 8 {
            issues.push("Password must be at least 8 characters".to_string());
        }
        // Upper bound: Argon2 cost grows with input size, so an unbounded
        // password on a public endpoint is a cheap CPU-exhaustion vector.
        if password.len() > MAX_PASSWORD_BYTES {
            issues.push(format!(
                "Password must be at most {MAX_PASSWORD_BYTES} bytes"
            ));
        }
        if !password.chars().any(|c| c.is_uppercase()) {
            issues.push("Password must contain at least one uppercase letter".to_string());
        }
        if !password.chars().any(|c| c.is_lowercase()) {
            issues.push("Password must contain at least one lowercase letter".to_string());
        }
        if !password.chars().any(|c| c.is_numeric()) {
            issues.push("Password must contain at least one number".to_string());
        }

        if issues.is_empty() {
            Ok(())
        } else {
            Err(issues)
        }
    }

    /// Hash password using Argon2id.
    pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
        use argon2::{Argon2, PasswordHasher};

        let argon2 = Argon2::default();
        // password-hash 0.6: `hash_password` generates a random salt internally.
        let hash = argon2.hash_password(password.as_bytes())?;
        Ok(hash.to_string())
    }

    /// Verify password against hash.
    pub fn verify_password(
        password: &str,
        hash: &str,
    ) -> Result<bool, argon2::password_hash::Error> {
        use argon2::{Argon2, PasswordHash, PasswordVerifier};

        let parsed_hash = PasswordHash::new(hash)?;
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &parsed_hash)
            .is_ok())
    }

    /// [`Self::hash_password`] run on the blocking pool. Argon2 is
    /// deliberately CPU-heavy; running it inline would stall a Tokio worker
    /// thread for every login/registration.
    pub async fn hash_password_blocking(password: &str) -> Result<String, String> {
        let password = password.to_owned();
        tokio::task::spawn_blocking(move || Self::hash_password(&password))
            .await
            .map_err(|e| format!("password hashing task failed: {e}"))?
            .map_err(|e| e.to_string())
    }

    /// [`Self::verify_password`] run on the blocking pool (see
    /// [`Self::hash_password_blocking`]).
    pub async fn verify_password_blocking(password: &str, hash: &str) -> Result<bool, String> {
        let password = password.to_owned();
        let hash = hash.to_owned();
        tokio::task::spawn_blocking(move || Self::verify_password(&password, &hash))
            .await
            .map_err(|e| format!("password verify task failed: {e}"))?
            .map_err(|e| e.to_string())
    }

    /// Register a new portal user with email/password.
    ///
    /// N1: writes both `users` (source of truth, principal_kind='public')
    /// and `portal_users` (back-compat) inside a single transaction via
    /// [`UnifiedPortalUserRepo::create`]. Returns the resulting `PortalUser`
    /// so the existing response shape is preserved — we read it back from
    /// `portal_users` after the dual-write commits.
    pub async fn register(&self, email: &str, password: &str, name: &str) -> RegistrationResult {
        // Persist the canonical (trimmed) address: `validate_email` tolerates
        // surrounding whitespace, but a stored " a@b.sk " would never match the
        // login / reset / SSO lookups (they compare `LOWER(email)` exactly).
        let email = email.trim();
        let name = name.trim();

        // Validate email
        if !Self::validate_email(email) {
            return RegistrationResult::InvalidEmail;
        }

        // Validate password
        if let Err(issues) = Self::validate_password(password) {
            return RegistrationResult::WeakPassword(issues);
        }

        // Check if email already exists. We look in `users` (the unified
        // source of truth) — the unified repo's find_by_email also falls
        // back to portal_users for the unmerged-collision case, so this
        // detects a legacy portal-only row too.
        match self.unified.find_by_email(email).await {
            Ok(Some(_)) => {
                // Account-enumeration defense: the success path below spends
                // most of its wall-clock time in the Argon2 password hash.
                // Mirror that cost here so an attacker cannot distinguish
                // "email already registered" from "account created" by response
                // latency. The hash output is discarded; `black_box` stops the
                // optimizer from eliding the work. The route maps EmailExists
                // onto the same status + body as a real success.
                let _ = std::hint::black_box(Self::hash_password_blocking(password).await);
                return RegistrationResult::EmailExists;
            }
            Err(UnifiedPortalError::Db(e)) => {
                return RegistrationResult::DatabaseError(e.to_string())
            }
            Err(UnifiedPortalError::Collision { .. }) => {
                // Cannot happen on a read; defensive arm.
                return RegistrationResult::DatabaseError(
                    "unexpected collision on email lookup".to_string(),
                );
            }
            Ok(None) => {}
        }

        // Hash password
        let password_hash = match Self::hash_password_blocking(password).await {
            Ok(hash) => hash,
            Err(e) => return RegistrationResult::CryptoError(e),
        };

        // Phase 6: writes to users only (portal_users dropped in migration 00148).
        let unified_user = match self
            .unified
            .create(email, name, Some(&password_hash), Locale::default())
            .await
        {
            Ok(u) => u,
            Err(UnifiedPortalError::Db(sqlx::Error::Database(db_err)))
                if db_err.is_unique_violation() =>
            {
                // The email is taken after all: either a concurrent
                // registration won the race, or it belongs to a non-public
                // (staff/platform) principal that `find_by_email` — which only
                // sees public accounts — cannot report. Answer exactly like the
                // already-registered case instead of a 500 that would both
                // break the flow and leak that the address is in use.
                return RegistrationResult::EmailExists;
            }
            Err(UnifiedPortalError::Db(e)) => {
                return RegistrationResult::DatabaseError(e.to_string())
            }
            Err(UnifiedPortalError::Collision { .. }) => {
                // create() does not currently surface Collision but the type
                // permits it — treat as EmailExists.
                return RegistrationResult::EmailExists;
            }
        };

        // Read back the row via PortalRepository (now reads from users) to
        // get the PortalUser-shaped response the callers expect.
        let portal_user = match self.repo.find_user_by_id(unified_user.id).await {
            Ok(Some(p)) => p,
            Ok(None) => {
                return RegistrationResult::DatabaseError(
                    "registration succeeded but users row not found immediately".to_string(),
                )
            }
            Err(e) => return RegistrationResult::DatabaseError(e.to_string()),
        };

        RegistrationResult::Success(portal_user)
    }

    /// Generic credential-rejection body shared by every wrong-credential
    /// outcome of [`Self::login`]: unknown email, wrong password, AND an
    /// SSO-only account with no local password. Keeping all three byte-identical
    /// is what stops the 401 from disclosing which emails are registered or how
    /// an account signs in (account-enumeration oracle).
    const INVALID_CREDENTIALS: &str = "Invalid email or password";

    /// Map a login attempt's Argon2 verification result to an outcome message.
    /// Factored out (DB-free) so the account-enumeration invariant is
    /// unit-testable without a Postgres pool — mirroring the
    /// [`route_password_reset`] split used for the reset-timing fix.
    ///
    /// `verified` is:
    /// - `Some(Ok(true))`  — local password matched → success;
    /// - `Some(Ok(false))` — local password did not match → generic rejection;
    /// - `None`            — the account has no local password (SSO-only). It
    ///   MUST reject with the SAME generic body as a wrong password, or the
    ///   response enumerates which emails are registered SSO accounts;
    /// - `Some(Err(_))`    — the Argon2 verify *task* failed → server error
    ///   ("Login failed"), which is NOT a credential signal: it is also
    ///   returned for DB errors, so it can't be used to enumerate accounts.
    fn classify_login(verified: Option<Result<bool, String>>) -> Result<(), &'static str> {
        match verified {
            Some(Ok(true)) => Ok(()),
            Some(Ok(false)) => Err(Self::INVALID_CREDENTIALS),
            None => Err(Self::INVALID_CREDENTIALS),
            Some(Err(_)) => Err("Login failed"),
        }
    }

    /// Login with email/password.
    pub async fn login(&self, email: &str, password: &str) -> Result<PortalUser, &'static str> {
        // Find user by email
        // Bound the Argon2 input (see `MAX_PASSWORD_BYTES`); no stored
        // password can be longer, so this is simply a wrong credential.
        if password.len() > MAX_PASSWORD_BYTES {
            return Err(Self::INVALID_CREDENTIALS);
        }

        let user = match self.repo.find_user_by_email(email.trim()).await {
            Ok(Some(user)) => user,
            Ok(None) => {
                // Account-enumeration defense (same as `register`): the
                // found-account path spends its time in Argon2, so burn the
                // same cost here — otherwise response latency reveals whether
                // the email is registered.
                let _ = std::hint::black_box(Self::hash_password_blocking(password).await);
                return Err(Self::INVALID_CREDENTIALS);
            }
            Err(_) => return Err("Login failed"),
        };

        // Check password. An SSO-only account has no local password; answer
        // with the SAME generic message and timing as a wrong password so the
        // response does not disclose that the account exists (or how it signs
        // in). Burn an equivalent Argon2 cost on the no-password path, then let
        // `classify_login` collapse both to the shared generic body.
        let verified = match user.password_hash.as_ref() {
            Some(password_hash) => {
                Some(Self::verify_password_blocking(password, password_hash).await)
            }
            None => {
                let _ = std::hint::black_box(Self::hash_password_blocking(password).await);
                None
            }
        };

        Self::classify_login(verified).map(|()| user)
    }

    /// Create or update user from PM SSO.
    /// This is called after successful OAuth callback.
    ///
    /// N1: dual-writes via [`UnifiedPortalUserRepo::sso_upsert`]. Email
    /// collisions with non-public principals are NOT silently overwritten —
    /// they surface as [`SsoResult::ProviderError`] with a "collision"
    /// message after the unified repo queues a `user_merge_collisions` row
    /// for human review (defends leak #7 the same way the merge migration
    /// does).
    pub async fn upsert_sso_user(&self, pm_user_id: Uuid, email: &str, name: &str) -> SsoResult {
        // Phase 6 (review follow-up): the legacy portal_users.pm_user_id
        // back-pointer is gone. The unified `sso_upsert` keys on email,
        // so the only meaningful "is this a returning user?" signal is
        // whether a `users` row already exists for this email.
        let was_existing = matches!(self.repo.find_user_by_email(email).await, Ok(Some(_)));

        match self
            .unified
            .sso_upsert("pm_sso", Some(pm_user_id), email, name)
            .await
        {
            Ok(user) => {
                // Phase 6: find_user_by_id now reads from users directly.
                match self.repo.find_user_by_id(user.id).await {
                    Ok(Some(p)) => {
                        if was_existing {
                            SsoResult::LoggedIn(p)
                        } else {
                            SsoResult::Created(p)
                        }
                    }
                    Ok(None) => {
                        tracing::error!(
                            user_id = %user.id,
                            "SSO upsert succeeded but users row not immediately visible"
                        );
                        SsoResult::ProviderError("internal".to_string())
                    }
                    Err(e) => {
                        tracing::error!(
                            error = %e,
                            user_id = %user.id,
                            "SSO upsert: failed to re-read users row after upsert"
                        );
                        SsoResult::ProviderError("internal".to_string())
                    }
                }
            }
            Err(UnifiedPortalError::Collision { existing_user_id }) => {
                // SECURITY (H1): the upstream IdP/SSO client receives only a
                // sanitised error code. The collision details (email, target
                // user_id) stay in the server-side log.
                tracing::warn!(
                    email_hash = %common::email_log_hash(email),
                    existing_user_id = %existing_user_id,
                    "SSO upsert refused: email belongs to a non-public principal (collision queued)"
                );
                SsoResult::ProviderError("collision".to_string())
            }
            Err(UnifiedPortalError::Db(e)) => {
                tracing::error!(
                    error = %e,
                    email_hash = %common::email_log_hash(email),
                    "SSO upsert failed with database error"
                );
                SsoResult::ProviderError("internal".to_string())
            }
        }
    }

    /// Get user by ID.
    pub async fn get_user(&self, user_id: Uuid) -> Result<Option<PortalUser>, String> {
        self.repo
            .find_user_by_id(user_id)
            .await
            .map_err(|e| e.to_string())
    }

    /// Update user profile.
    ///
    /// N1: dual-writes via [`UnifiedPortalUserRepo::update_profile`] so the
    /// unified `users` row is updated first and `portal_users` is mirrored
    /// in the same transaction. Returns the resulting `PortalUser` (read
    /// back from `portal_users`) to keep the existing response shape.
    pub async fn update_profile(
        &self,
        user_id: Uuid,
        name: Option<String>,
        profile_image_url: Option<String>,
        locale: Option<String>,
    ) -> Result<PortalUser, String> {
        // The unified repo is keyed by `users.id`. Resolve a portal-side id
        // to the matching users id when the legacy caller passes a portal
        // user id (the registration flow above returns portal_users.id in
        // its UserInfo, so legacy clients hit /users/me with that id).
        let users_id = self
            .resolve_users_id(user_id)
            .await
            .map_err(|e| e.to_string())?;
        let update = UpdateProfile {
            name: name.clone(),
            profile_image_url: profile_image_url.clone(),
            locale: locale.clone(),
        };
        // Phase 6: unified write goes to users only (portal_users dropped in 00148).
        let _ = self
            .unified
            .update_profile(users_id, update)
            .await
            .map_err(|e| e.to_string())?;

        // Read back via PortalRepository (now reads from users) to get the
        // PortalUser-shaped response the callers expect.
        self.repo
            .find_user_by_id(users_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "user not found after update".to_string())
    }

    /// Resolve a caller-supplied user id (could be either `users.id` or
    /// `portal_users.id` depending on whether the legacy or unified path
    /// owned the issuance) to a `users.id`. If the id already maps to a
    /// `users` row, return it; otherwise, look it up through the
    /// portal_origin_id back-pointer.
    // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
    // The `users` identity table is shared across tenants; resolving an id to a
    // canonical users.id row is a cross-tenant identity operation by design.
    async fn resolve_users_id(&self, id: Uuid) -> Result<Uuid, String> {
        let pool = self.repo.pool();
        // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
        if let Some(uid) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(uid);
        }
        if let Some(uid) =
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE portal_origin_id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?
        {
            return Ok(uid);
        }
        Err(format!("no users row for id {id}"))
    }

    /// Resolve a `portal_users.id` (or users.id) to its `users.id`.
    ///
    /// Phase 6: `portal_users` has been dropped (migration 00148). All
    /// portal user records now live in `users`. The id passed in IS the
    /// users.id — we just check it exists and return it.
    // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
    // Cross-tenant identity lookup: users table is global by design.
    async fn lookup_users_id_for_portal_id(&self, portal_id: Uuid) -> Result<Uuid, String> {
        let pool = self.repo.pool();
        // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
        if let Some(uid) = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM users WHERE id = $1 AND principal_kind = 'public'",
        )
        .bind(portal_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?
        {
            return Ok(uid);
        }
        // Also check by portal_origin_id for any historic back-pointer still in use.
        if let Some(uid) =
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE portal_origin_id = $1")
                .bind(portal_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?
        {
            return Ok(uid);
        }
        // Fall back: return the id as-is and let the caller fail gracefully.
        Ok(portal_id)
    }

    /// Resolve `users.id` to its legacy `portal_users.id` back-pointer.
    ///
    /// Phase 6: `portal_users` has been dropped. Returns `users.portal_origin_id`
    /// which is now a plain UUID column (no FK) kept for historical audit.
    /// Returns `None` if no back-pointer exists (rows created after Phase 2.5).
    // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
    // Cross-tenant identity lookup: users table is global by design.
    async fn resolve_portal_id(&self, users_id: Uuid) -> Result<Option<Uuid>, String> {
        let pool = self.repo.pool();
        // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
        let pid = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT portal_origin_id FROM users WHERE id = $1",
        )
        .bind(users_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?
        .flatten();
        Ok(pid)
    }

    /// Change the password of a signed-in portal user after verifying the
    /// current one.
    pub async fn change_password(
        &self,
        user_id: Uuid,
        current_password: &str,
        new_password: &str,
    ) -> Result<ChangePasswordResult, String> {
        if let Err(issues) = Self::validate_password(new_password) {
            return Ok(ChangePasswordResult::PasswordTooWeak(issues));
        }

        let user = match self
            .repo
            .find_user_by_id(user_id)
            .await
            .map_err(|e| e.to_string())?
        {
            Some(user) => user,
            None => return Ok(ChangePasswordResult::WrongCurrentPassword),
        };

        // SSO-only accounts have no local password to verify against; they set
        // one through the emailed reset link instead.
        let Some(current_hash) = user.password_hash.as_ref() else {
            return Ok(ChangePasswordResult::NoLocalPassword);
        };
        if current_password.len() > MAX_PASSWORD_BYTES
            || !Self::verify_password_blocking(current_password, current_hash).await?
        {
            return Ok(ChangePasswordResult::WrongCurrentPassword);
        }

        let new_hash = Self::hash_password_blocking(new_password).await?;
        let updated = self
            .unified
            .update_password_hash(user.id, &new_hash)
            .await
            .map_err(|e| e.to_string())?;
        if !updated {
            return Err("password update matched no public user row".to_string());
        }

        Ok(ChangePasswordResult::Success)
    }

    /// Response-path lookup for a password-reset request.
    ///
    /// Does ONLY the email lookup — the same single DB read whether or not the
    /// email maps to an account — and returns the identity the delivery task
    /// needs. It deliberately performs NONE of the account-specific
    /// side-effects (the two token DB writes and the SMTP send): those run off
    /// the response path via [`route_password_reset`] + [`deliver_password_reset`].
    ///
    /// CWE-208: doing the token-issue + email inline made the found-account
    /// path measurably slower than the no-account path, so response latency
    /// leaked account existence even though the HTTP status/body are identical.
    /// Keeping the response path down to this one shared lookup is what makes
    /// the two paths timing-indistinguishable.
    pub async fn find_reset_user(&self, email: &str) -> Result<Option<ResetUser>, String> {
        let user = self
            .repo
            .find_user_by_email(email)
            .await
            .map_err(|e| e.to_string())?;

        Ok(user.map(|u| ResetUser {
            id: u.id,
            name: u.name,
            locale: u.locale,
        }))
    }

    /// Verify a reset token and replace the user's password hash.
    pub async fn confirm_password_reset(
        &self,
        reset_repo: &PortalPasswordResetRepository,
        plaintext_token: &str,
        new_password: &str,
    ) -> Result<PasswordResetConfirmResult, String> {
        if let Err(issues) = Self::validate_password(new_password) {
            return Ok(PasswordResetConfirmResult::PasswordTooWeak(issues));
        }

        let token_hash = sha256_hex(plaintext_token);
        let token = reset_repo
            .find_by_token_hash(&token_hash)
            .await
            .map_err(|e| e.to_string())?;

        let token = match token {
            Some(t) if t.is_valid() => t,
            Some(_) => return Ok(PasswordResetConfirmResult::Expired),
            None => return Ok(PasswordResetConfirmResult::InvalidToken),
        };

        let new_hash = Self::hash_password_blocking(new_password).await?;

        // Phase 6: portal_users dropped (migration 00148). portal_password_reset_tokens.portal_user_id
        // now references users(id) directly (FK repointed by migration 00148). The token id
        // IS the users.id — no lookup needed.
        let users_id = self
            .lookup_users_id_for_portal_id(token.portal_user_id)
            .await
            .map_err(|e| e.to_string())?;
        let unified_ok = self
            .unified
            .update_password_hash(users_id, &new_hash)
            .await
            .map_err(|e| e.to_string())?;

        // Fallback: if the unified write was a no-op (no public-kind users row
        // matched), also try the direct repo path. Both now read/write users.
        if !unified_ok {
            self.repo
                .update_password_hash(token.portal_user_id, &new_hash)
                .await
                .map_err(|e| e.to_string())?;
        }

        // Single-use: mark the token consumed and invalidate any other
        // outstanding tokens for the same user (a stolen-but-unused token
        // can't be used after a password change).
        reset_repo
            .mark_used(token.id)
            .await
            .map_err(|e| e.to_string())?;
        reset_repo
            .invalidate_user_tokens(token.portal_user_id)
            .await
            .map_err(|e| e.to_string())?;

        // A password reset is the account-recovery path after a suspected
        // compromise: every existing session (web cookie + mobile bearer) must
        // die with the old password, or whoever holds one keeps access for up
        // to the 7-day session lifetime. Best-effort — the password is already
        // changed, so a failure here is logged rather than failing the reset.
        if let Err(e) = self.repo.delete_user_sessions(users_id).await {
            tracing::error!(
                error = %e,
                user_id = %users_id,
                "Failed to revoke sessions after password reset"
            );
        }

        Ok(PasswordResetConfirmResult::Success)
    }
}

/// Maximum accepted password size in bytes (registration, reset and login).
pub const MAX_PASSWORD_BYTES: usize = 256;

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

/// Issue a reset token and email the link — the account-specific side-effects
/// that must run OFF the HTTP response path.
///
/// Invalidates any outstanding tokens for the user, mints a fresh token (only
/// its hash is persisted), writes it, and sends the localized reset link.
/// Every step is best-effort: errors are logged, never surfaced, because by
/// the time this runs the HTTP response has already been returned — generic
/// and account-independent. This is the body [`route_password_reset`] spawns.
///
/// CWE-208: this function does the two DB writes and the SMTP send that the
/// no-account path does not. Running it off the response path (rather than
/// awaiting it inline) is what keeps the found-account and no-account requests
/// timing-indistinguishable, closing the latency side-channel an attacker
/// could otherwise use to enumerate registered emails.
pub async fn deliver_password_reset(
    reset_repo: PortalPasswordResetRepository,
    mailer: std::sync::Arc<dyn crate::services::PasswordResetMailer>,
    email: String,
    user: ResetUser,
) {
    // Per-account cooldown: the request endpoint is unauthenticated, so
    // without this anyone could flood a user's inbox with reset emails. If a
    // token was issued recently, silently skip (the HTTP response was already
    // a generic 200, so this leaks nothing about the account).
    match reset_repo
        .has_recent_token(user.id, PASSWORD_RESET_COOLDOWN_SECONDS)
        .await
    {
        Ok(true) => {
            tracing::info!(
                email_hash = %common::email_log_hash(&email),
                "Password reset suppressed: cooldown active"
            );
            return;
        }
        Ok(false) => {}
        Err(e) => {
            tracing::error!(error = %e, "Password reset: failed to check cooldown");
            return;
        }
    }

    // Burn any existing tokens before issuing a new one.
    if let Err(e) = reset_repo.invalidate_user_tokens(user.id).await {
        tracing::error!(error = %e, "Password reset: failed to invalidate existing tokens");
        return;
    }

    // 32 cryptographically-random bytes → URL-safe base64 → ~43 char token we
    // surface to the user via email. A failure of the OS entropy source is
    // logged and aborts delivery rather than panicking the worker.
    let (plaintext_token, token_hash) = match generate_reset_token() {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, "Password reset: OS RNG unavailable, cannot issue token");
            return;
        }
    };
    let expires_at = Utc::now() + Duration::minutes(PASSWORD_RESET_TTL_MINUTES);

    if let Err(e) = reset_repo
        .create(CreatePortalPasswordResetToken {
            portal_user_id: user.id,
            token_hash,
            expires_at,
        })
        .await
    {
        tracing::error!(error = %e, "Password reset: failed to persist token");
        return;
    }

    let locale = Locale::parse(&user.locale);
    match mailer
        .send_reset_link(&email, &user.name, &plaintext_token, locale)
        .await
    {
        Ok(()) => tracing::info!(
            email_hash = %common::email_log_hash(&email),
            "Password reset link dispatched"
        ),
        // Delivery failed at the transport. The response was already a generic
        // 200; log loudly so operators notice — we never silently drop a token.
        Err(e) => tracing::error!(
            error = %e,
            email_hash = %common::email_log_hash(&email),
            "Failed to send password reset email"
        ),
    }
}

/// Dispatch a password-reset request's side-effects OFF the HTTP response path.
///
/// CWE-208: the found-account path performs two DB writes plus an SMTP send
/// that the no-account path does not. Awaiting them inline makes the found
/// path measurably slower, leaking account existence through response latency
/// even though the HTTP status and body are identical for both. We
/// `tokio::spawn` the delivery so the response returns in account-independent
/// wall-clock time; when `found` is false there is nothing to deliver, so the
/// future is dropped un-spawned and no work is scheduled.
///
/// This mirrors the fire-and-forget background-task idiom already used by the
/// reality-server alert workers (`FavoriteAlertWorker` et al.): the join handle
/// is intentionally detached.
pub fn route_password_reset<Fut>(found: bool, deliver: Fut) -> ResetRouteOutcome
where
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    if found {
        // Detached on purpose: the response must not wait on the delivery.
        tokio::spawn(deliver);
        ResetRouteOutcome::Dispatched
    } else {
        // Unknown email: drop the (un-spawned) delivery future. The no-account
        // path and the found path have now done exactly the same response-path
        // work — a single email lookup — so they are timing-indistinguishable.
        drop(deliver);
        ResetRouteOutcome::NoAccount
    }
}

/// Generate a fresh password-reset token.
///
/// 32 bytes of OS entropy → URL-safe base64 (no padding, ~43 chars) → its
/// SHA-256 hex digest. Returns `(plaintext_token, token_hash)`: only the hash
/// is persisted, the plaintext goes into the email link.
///
/// Called once per real reset from [`deliver_password_reset`] (the spawned,
/// off-response-path delivery task). A failure of the OS entropy source
/// propagates as an error rather than panicking the worker; the caller logs it
/// and aborts delivery while the already-returned response stays
/// enumeration-safe.
fn generate_reset_token() -> Result<(String, String), String> {
    let mut bytes = [0u8; 32];
    rand::rngs::SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|e| format!("OS RNG unavailable: {e}"))?;
    let plaintext_token =
        base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes);
    let token_hash = sha256_hex(&plaintext_token);
    Ok((plaintext_token, token_hash))
}

#[cfg(test)]
mod reset_token_timing_tests {
    //! `request_password_reset` must be timing-indistinguishable between the
    //! "email exists" and "email does not exist" cases, or response latency
    //! enumerates registered emails even though the HTTP status/body are
    //! identical (CWE-208).
    //!
    //! The real fix is structural, not a compensating-work trick: the two DB
    //! writes + the SMTP send happen only for a real account, so instead of
    //! trying to make the no-account path spend the same time, we move that
    //! heavy work OFF the response path. [`route_password_reset`] spawns the
    //! delivery and returns immediately; the response path does only the one
    //! shared email lookup for both cases.
    //!
    //! These tests pin that property. `found_path_does_not_block_on_delivery`
    //! would FAIL against the old inline-await design (the response would block
    //! for the full delivery), which is exactly the regression we are guarding.
    use super::{generate_reset_token, route_password_reset, sha256_hex, ResetRouteOutcome};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn generate_reset_token_shape_is_stable() {
        let (token, hash) = generate_reset_token().expect("OS RNG available");
        // 32 bytes → URL-safe base64 (no padding) → 43 chars.
        assert_eq!(token.len(), 43, "token should be 43 URL-safe base64 chars");
        // SHA-256 hex digest is 64 chars and is exactly sha256(token).
        assert_eq!(hash.len(), 64, "hash should be 64 hex chars");
        assert_eq!(hash, sha256_hex(&token), "hash must be sha256 of the token");
        // Successive calls differ — proves the CSPRNG actually ran, which is
        // the per-reset cost now carried entirely by the off-path delivery.
        let (token2, _) = generate_reset_token().expect("OS RNG available");
        assert_ne!(token, token2, "CSPRNG must produce distinct tokens");
    }

    /// The found-account path must return WITHOUT waiting for the (slow)
    /// side-effects — issuing the token (2 DB writes) and sending the email.
    /// We stand in a 300 ms delivery future and assert the response path
    /// returns near-instantly and the delivery still completes afterwards,
    /// off the response path. Against the pre-fix inline-await design this
    /// assertion fails (the response would block for ~300 ms).
    #[tokio::test]
    async fn found_path_does_not_block_on_delivery() {
        let delivered = Arc::new(AtomicBool::new(false));
        let flag = delivered.clone();

        let start = Instant::now();
        let outcome = route_password_reset(true, async move {
            // Stand-in for invalidate + create + SMTP send.
            tokio::time::sleep(Duration::from_millis(300)).await;
            flag.store(true, Ordering::SeqCst);
        });
        let elapsed = start.elapsed();

        assert_eq!(outcome, ResetRouteOutcome::Dispatched);
        assert!(
            elapsed < Duration::from_millis(100),
            "found path must return before delivery runs (CWE-208); took {elapsed:?}"
        );
        assert!(
            !delivered.load(Ordering::SeqCst),
            "delivery must not have completed on the response path"
        );

        // …but the dispatched delivery still runs to completion, off-path.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(
            delivered.load(Ordering::SeqCst),
            "dispatched delivery must still complete in the background"
        );
    }

    /// The no-account path returns just as fast and schedules no work at all,
    /// so it is timing-indistinguishable from the found path — both do only the
    /// shared email lookup before returning.
    #[tokio::test]
    async fn no_account_path_returns_fast_and_dispatches_nothing() {
        let ran = Arc::new(AtomicBool::new(false));
        let flag = ran.clone();

        let start = Instant::now();
        let outcome = route_password_reset(false, async move {
            flag.store(true, Ordering::SeqCst);
        });
        let elapsed = start.elapsed();

        assert_eq!(outcome, ResetRouteOutcome::NoAccount);
        assert!(
            elapsed < Duration::from_millis(100),
            "no-account path must return immediately; took {elapsed:?}"
        );

        // Give any (erroneously) spawned task a chance to run, then prove none did.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !ran.load(Ordering::SeqCst),
            "no-account path must not dispatch side-effects"
        );
    }
}

#[cfg(test)]
mod password_length_tests {
    //! Password minimum length is counted in Unicode scalars, not UTF-8 bytes,
    //! so an all-accented password of 8 characters is accepted and a 7-char one
    //! is rejected — matching the "at least 8 characters" message. Byte counting
    //! previously let a short accented password slip past the minimum.
    use super::UserHandler;

    /// 8 accented lowercase chars + an uppercase + a digit satisfies every rule;
    /// its byte length is far above 8 but its character count is what matters.
    #[test]
    fn accented_password_counts_characters_not_bytes() {
        // 8 chars: ' á' x6 then 'A1' → 8 scalars, >8 bytes.
        let pw = "ááááááA1";
        assert_eq!(pw.chars().count(), 8);
        assert!(pw.len() > 8, "precondition: byte length exceeds char count");
        assert!(UserHandler::validate_password(pw).is_ok());
    }

    /// 7 characters must still fail the minimum even though the byte length
    /// exceeds 8 (the old byte check wrongly accepted this).
    #[test]
    fn short_accented_password_is_rejected() {
        let pw = "áááááA1"; // 7 scalars, >8 bytes
        assert_eq!(pw.chars().count(), 7);
        assert!(pw.len() > 8);
        let issues = UserHandler::validate_password(pw).unwrap_err();
        assert!(issues.iter().any(|m| m.contains("at least 8 characters")));
    }
}

#[cfg(test)]
mod login_account_enumeration_tests {
    //! A registered SSO-only account (one with no local password hash) must
    //! answer a login attempt with the EXACT same body as a wrong password.
    //!
    //! Returning a distinct message — the pre-fix `.ok_or("Account uses SSO
    //! login")?` — turns the 401 into an account-existence oracle: an attacker
    //! submitting candidate emails learns which ones are registered SSO
    //! accounts from the differentiated response (and, because that arm
    //! short-circuited before the Argon2 verify, from a timing side-channel
    //! too). The behavioural fix shipped in #4133; these tests pin
    //! `classify_login` — the DB-free decision `login` delegates to — so the
    //! invariant can't silently regress again.
    use super::UserHandler;

    /// The generic body every credential rejection must share.
    const GENERIC: &str = "Invalid email or password";

    /// Core regression: an SSO-only account (`None`) and a wrong password
    /// (`Some(Ok(false))`) must be byte-identical. This assertion FAILS against
    /// the pre-#4133 handler, which returned the distinct "Account uses SSO
    /// login" for the no-local-password path.
    #[test]
    fn sso_only_account_is_indistinguishable_from_wrong_password() {
        let sso_only = UserHandler::classify_login(None);
        let wrong_password = UserHandler::classify_login(Some(Ok(false)));

        assert_eq!(sso_only, Err(GENERIC), "SSO-only must use the generic body");
        assert_eq!(wrong_password, Err(GENERIC));
        assert_eq!(
            sso_only, wrong_password,
            "an SSO-only account must reject with the same body as a wrong password"
        );
    }

    /// A correct local password still succeeds, and a verify *task* failure is
    /// a server error — deliberately NOT the generic credential body, so it
    /// stays a non-enumerating outcome (the same string is returned for DB
    /// errors, so it reveals nothing about the account).
    #[test]
    fn success_and_task_failure_are_unchanged() {
        assert_eq!(UserHandler::classify_login(Some(Ok(true))), Ok(()));
        assert_eq!(
            UserHandler::classify_login(Some(Err("verify task panicked".to_string()))),
            Err("Login failed"),
        );
    }
}

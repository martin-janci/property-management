//! Authentication service (Epic 1).

use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Algorithm, Argon2, Params, Version,
};
use rand::{rngs::SysRng as RandSysRng, TryRng};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Authentication service errors.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Password hashing failed")]
    HashingFailed,

    #[error("Password verification failed")]
    VerificationFailed,

    #[error("Invalid password")]
    InvalidPassword,

    #[error("Token generation failed")]
    TokenGenerationFailed,

    #[error("Invalid Argon2 parameters")]
    InvalidParameters,
}

/// Process-global cap on concurrently running Argon2 password hashes.
///
/// Sized to the available CPU parallelism: more concurrent hashes than cores
/// cannot finish any faster, they only multiply the transient Argon2 memory
/// (64 MiB each at the default parameters).
pub(crate) fn password_hash_limiter() -> &'static tokio::sync::Semaphore {
    static LIMITER: std::sync::LazyLock<tokio::sync::Semaphore> = std::sync::LazyLock::new(|| {
        let permits = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .max(1);
        tokio::sync::Semaphore::new(permits)
    });
    &LIMITER
}

/// Authentication service for password hashing and token generation.
#[derive(Clone)]
pub struct AuthService {
    argon2: Argon2<'static>,
}

impl Default for AuthService {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthService {
    /// Create a new AuthService, falling back to safe defaults if the
    /// env-derived Argon2id parameters are invalid.
    ///
    /// Infallible wrapper over [`Self::try_new`] for the many call sites
    /// (notably `AppState::new`) that are not themselves fallible. The env
    /// overrides are operator-controlled, so an extreme combination (e.g. a
    /// large `PPT_ARGON2_P_COST` making `m_cost < 8 * p_cost`) can be rejected
    /// by the argon2 crate. That rejection must NEVER crash the server at
    /// startup: instead of panicking, this logs the misconfiguration and
    /// degrades to the OWASP/P1-08 floor parameters ([`Params::DEFAULT`] =
    /// m=19456 KiB, t=2, p=1), which are the documented policy minimum — so
    /// the fallback never hashes below policy. Callers that want to surface
    /// the error (e.g. fail startup loudly) should use [`Self::try_new`].
    pub fn new() -> Self {
        Self::try_new().unwrap_or_else(|_| {
            tracing::error!(
                "Falling back to the OWASP/P1-08 floor Argon2id parameters \
                 (m=19456 KiB, t=2, p=1) after an invalid PPT_ARGON2_* override; \
                 fix PPT_ARGON2_M_COST_KIB / PPT_ARGON2_T_COST / PPT_ARGON2_P_COST \
                 to restore the tuned cost"
            );
            Self {
                argon2: Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::DEFAULT),
            }
        })
    }

    /// Fallible constructor: resolve the Argon2id parameters from env and
    /// return an error (rather than panic) when the resulting combination is
    /// rejected by the argon2 crate.
    ///
    /// P1-08: tune Argon2id above the OWASP minimum. Argon2::default()
    /// uses (m=19456 KiB, t=2, p=1) which is the documented floor; for
    /// 2026 production traffic we want a higher memory cost so attackers
    /// can't trivially scale GPU/ASIC verification. Parameters are
    /// overridable via env (PPT_ARGON2_M_COST_KIB, PPT_ARGON2_T_COST,
    /// PPT_ARGON2_P_COST) for ops tuning on slower hardware, but each
    /// override is clamped UP to the P1-08 floor below: a misconfiguration
    /// can only make hashing *more* expensive, never weaken it below policy.
    pub fn try_new() -> Result<Self, AuthError> {
        // P1-08 / OWASP Argon2id minimums. Env overrides are clamped up to
        // these so a below-floor value is silently strengthened rather than
        // silently accepted (which would hash passwords weaker than this code
        // documents).
        const M_COST_FLOOR_KIB: u32 = 19_456;
        const T_COST_FLOOR: u32 = 2;
        const P_COST_FLOOR: u32 = 1;

        let m_cost: u32 = std::env::var("PPT_ARGON2_M_COST_KIB")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(65_536) // 64 MiB
            .max(M_COST_FLOOR_KIB);
        let t_cost: u32 = std::env::var("PPT_ARGON2_T_COST")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(3)
            .max(T_COST_FLOOR);
        let p_cost: u32 = std::env::var("PPT_ARGON2_P_COST")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1)
            .max(P_COST_FLOOR);

        // Params are env-DERIVED, so `Params::new` can still legitimately fail
        // for an operator combination the argon2 crate rejects (e.g. an extreme
        // p_cost making m_cost < 8 * p_cost). Propagate that as a handled error
        // instead of panicking (a malformed override must not crash the server);
        // the infallible `new()` wrapper degrades to the floor params.
        let params = Params::new(m_cost, t_cost, p_cost, None).map_err(|e| {
            tracing::error!(
                m_cost_kib = m_cost,
                t_cost,
                p_cost,
                error = %e,
                "Invalid Argon2id parameters rejected by the argon2 crate \
                 (argon2 requires m_cost >= 8 * p_cost); check \
                 PPT_ARGON2_M_COST_KIB / PPT_ARGON2_T_COST / PPT_ARGON2_P_COST"
            );
            AuthError::InvalidParameters
        })?;
        tracing::info!(
            m_cost_kib = m_cost,
            t_cost,
            p_cost,
            "Argon2id password-hashing parameters resolved (env overrides clamped up to the P1-08 floor)"
        );
        Ok(Self {
            argon2: Argon2::new(Algorithm::Argon2id, Version::V0x13, params),
        })
    }

    /// Hash a password using Argon2id (NFR11).
    pub fn hash_password(&self, password: &str) -> Result<String, AuthError> {
        // password-hash 0.6: `hash_password` generates a random salt internally.
        let password_hash = self
            .argon2
            .hash_password(password.as_bytes())
            .map_err(|_| AuthError::HashingFailed)?
            .to_string();
        Ok(password_hash)
    }

    /// Verify a password against a hash.
    pub fn verify_password(&self, password: &str, hash: &str) -> Result<bool, AuthError> {
        let parsed_hash = PasswordHash::new(hash).map_err(|_| AuthError::VerificationFailed)?;
        Ok(self
            .argon2
            .verify_password(password.as_bytes(), &parsed_hash)
            .is_ok())
    }

    /// Async, non-blocking variant of [`Self::hash_password`].
    ///
    /// Argon2id at the P1-08 parameters (64 MiB, t=3 by default) is CPU- and
    /// memory-bound for ~100-300 ms. Running it inline in an async handler
    /// pins a Tokio worker for that whole time, so a handful of concurrent
    /// logins/registrations can stall every other request on the runtime.
    /// This runs the hash on the blocking pool, and caps concurrent hashes
    /// (and thus peak transient Argon2 memory) via [`password_hash_limiter`].
    pub async fn hash_password_async(&self, password: String) -> Result<String, AuthError> {
        let _permit = password_hash_limiter()
            .acquire()
            .await
            .map_err(|_| AuthError::HashingFailed)?;
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.hash_password(&password))
            .await
            .map_err(|_| AuthError::HashingFailed)?
    }

    /// Async, non-blocking variant of [`Self::verify_password`]
    /// (see [`Self::hash_password_async`] for the rationale).
    pub async fn verify_password_async(
        &self,
        password: String,
        hash: String,
    ) -> Result<bool, AuthError> {
        let _permit = password_hash_limiter()
            .acquire()
            .await
            .map_err(|_| AuthError::VerificationFailed)?;
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.verify_password(&password, &hash))
            .await
            .map_err(|_| AuthError::VerificationFailed)?
    }

    /// Generate a secure random token (for email verification, password reset).
    ///
    /// Uses `rand::rngs::OsRng` (OS-backed CSPRNG) rather than `thread_rng`,
    /// so token generation does not depend on the ChaCha20 thread-local state
    /// being correctly seeded — important for one-shot tokens that are used as
    /// a shared secret between email recipient and server.
    ///
    /// A failure of the OS CSPRNG must not panic the request task: it is mapped
    /// to `AuthError::TokenGenerationFailed` so the caller (email-verification /
    /// password-reset handlers) returns a clean 500 instead of aborting the
    /// task. Mirrors the graceful `try_fill_bytes` handling in `totp.rs`.
    pub fn generate_token(&self) -> Result<String, AuthError> {
        let mut rng = RandSysRng;
        let mut bytes = [0u8; 32];
        rng.try_fill_bytes(&mut bytes).map_err(|e| {
            tracing::error!(error = %e, "OS CSPRNG failed while generating token");
            AuthError::TokenGenerationFailed
        })?;
        Ok(hex::encode(bytes))
    }

    /// Hash a token for storage (we don't store plain tokens).
    pub fn hash_token(&self, token: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        hex::encode(hasher.finalize())
    }

    /// Validate password requirements.
    /// - Minimum 8 characters
    /// - At least 1 uppercase letter
    /// - At least 1 number
    pub fn validate_password(password: &str) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        if password.len() < 8 {
            errors.push("Password must be at least 8 characters".to_string());
        }

        if !password.chars().any(|c| c.is_uppercase()) {
            errors.push("Password must contain at least one uppercase letter".to_string());
        }

        if !password.chars().any(|c| c.is_numeric()) {
            errors.push("Password must contain at least one number".to_string());
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Validate email format.
    pub fn validate_email(email: &str) -> bool {
        // Basic email validation
        let parts: Vec<&str> = email.split('@').collect();
        if parts.len() != 2 {
            return false;
        }
        let domain_parts: Vec<&str> = parts[1].split('.').collect();
        if domain_parts.len() < 2 {
            return false;
        }
        !parts[0].is_empty() && domain_parts.iter().all(|p| !p.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializes every test that constructs an `AuthService` (i.e. reads the
    /// `PPT_ARGON2_*` env vars) or mutates those env vars. `std::env::set_var`
    /// races with concurrent `std::env::var` reads across threads, so the whole
    /// test binary must take this lock around any `AuthService::new()` call.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_password_hashing() {
        let _guard = ENV_LOCK.lock().unwrap();
        let service = AuthService::new();
        let password = "TestPassword123";
        let hash = service.hash_password(password).unwrap();

        assert!(hash.starts_with("$argon2"));
        assert!(service.verify_password(password, &hash).unwrap());
        assert!(!service.verify_password("wrong", &hash).unwrap());
    }

    #[test]
    fn test_token_generation() {
        let _guard = ENV_LOCK.lock().unwrap();
        let service = AuthService::new();
        let token1 = service.generate_token().unwrap();
        let token2 = service.generate_token().unwrap();

        assert_eq!(token1.len(), 64); // 32 bytes = 64 hex chars
        assert_ne!(token1, token2);
    }

    /// Regression (code-review-api-core-rng-expect-panic): `generate_token`
    /// must thread an OS-CSPRNG failure through its `Result` (as
    /// `AuthError::TokenGenerationFailed`) rather than abort the request task
    /// via `.expect("OS rng failed")`. An RNG fault on an email-verification /
    /// password-reset path must degrade to a handled 500, not a panic. If the
    /// function ever reverts to a panicking `-> String` signature, the
    /// `Result<String, AuthError>` annotation below stops compiling, which is
    /// the fails-before-fix guard for this finding.
    #[test]
    fn generate_token_is_fallible_not_panicking() {
        let _guard = ENV_LOCK.lock().unwrap();
        let service = AuthService::new();
        let token: Result<String, AuthError> = service.generate_token();
        let token = token.expect("OS CSPRNG is available in the test environment");
        assert_eq!(token.len(), 64, "unexpected token length: {token}");
        assert!(
            token.chars().all(|c| c.is_ascii_hexdigit()),
            "token contains non-hex chars: {token}"
        );
    }

    /// P1-08: an operator env override below the documented OWASP floor must be
    /// clamped UP, never accepted as-is — otherwise a misconfigured deploy
    /// silently hashes passwords weaker than policy. Fails before the clamp fix
    /// (raw `m_cost=1024` is used); passes after (clamped to >= 19456 KiB).
    #[test]
    fn env_cost_below_floor_is_clamped_up() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var("PPT_ARGON2_M_COST_KIB", "1024"); // below the 19456 KiB floor
        std::env::set_var("PPT_ARGON2_T_COST", "1"); // below the t>=2 floor
        let service = AuthService::new();
        std::env::remove_var("PPT_ARGON2_M_COST_KIB");
        std::env::remove_var("PPT_ARGON2_T_COST");

        let params = service.argon2.params();
        assert!(
            params.m_cost() >= 19_456,
            "m_cost {} was not clamped up to the P1-08 floor (19456 KiB)",
            params.m_cost()
        );
        assert!(
            params.t_cost() >= 2,
            "t_cost {} was not clamped up to the P1-08 floor (2)",
            params.t_cost()
        );
    }

    /// Regression (code-review-api-core-auth-argon2-params-expect-panic):
    /// an extreme operator override (`PPT_ARGON2_P_COST`) makes the argon2
    /// crate reject the parameter combination (`m_cost < 8 * p_cost`). That
    /// rejection must NOT crash the server: the infallible `new()` wrapper
    /// degrades to the OWASP/P1-08 floor params instead. Before the fix
    /// `new()` called `panic!` in the `Err` arm of `Params::new(...)`, so
    /// this test aborts the binary on the pre-fix code (the fails-before-fix
    /// guard) — it intentionally uses only the pre-existing public surface so
    /// it compiles against both the pre-fix and post-fix code.
    #[test]
    fn invalid_argon2_params_do_not_panic() {
        let _guard = ENV_LOCK.lock().unwrap();
        // 8 * 10000 = 80000 KiB > the 65536 KiB default m_cost, which the
        // argon2 crate rejects (it requires m_cost >= 8 * p_cost).
        std::env::set_var("PPT_ARGON2_P_COST", "10000");
        let service = AuthService::new(); // panicked before the fix
        std::env::remove_var("PPT_ARGON2_P_COST");

        // new() degraded to the OWASP/P1-08 floor instead of crashing, and the
        // fallback service still hashes and verifies correctly.
        let params = service.argon2.params();
        assert!(
            params.m_cost() >= 19_456,
            "fallback m_cost {} is below the P1-08 floor",
            params.m_cost()
        );
        let hash = service.hash_password("TestPassword123").unwrap();
        assert!(service.verify_password("TestPassword123", &hash).unwrap());
    }

    /// Companion to `invalid_argon2_params_do_not_panic`: the fallible
    /// constructor surfaces a rejected parameter combination as a handled
    /// `AuthError::InvalidParameters` rather than panicking, so a caller that
    /// wants to fail startup loudly can.
    #[test]
    fn try_new_surfaces_invalid_params_as_error() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var("PPT_ARGON2_P_COST", "10000");
        let fallible = AuthService::try_new();
        std::env::remove_var("PPT_ARGON2_P_COST");
        assert!(
            matches!(fallible, Err(AuthError::InvalidParameters)),
            "try_new must surface rejected argon2 params as Err(InvalidParameters)"
        );
    }

    #[test]
    fn test_password_validation() {
        assert!(AuthService::validate_password("ValidPass1").is_ok());
        assert!(AuthService::validate_password("short").is_err());
        assert!(AuthService::validate_password("nouppercase1").is_err());
        assert!(AuthService::validate_password("NoNumbers").is_err());
    }

    #[test]
    fn test_email_validation() {
        assert!(AuthService::validate_email("test@example.com"));
        assert!(AuthService::validate_email("user.name@domain.co.uk"));
        assert!(!AuthService::validate_email("invalid"));
        assert!(!AuthService::validate_email("no@domain"));
        assert!(!AuthService::validate_email("@nodomain.com"));
    }
}

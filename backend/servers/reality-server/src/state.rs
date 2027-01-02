//! Application state for Reality Server.
//!
//! Contains shared services and configuration for SSO, user management, and portal repositories.
//! Epic 104: Includes PM API health client and SSO token validation caching.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use tokio::sync::{Mutex, RwLock};

use db::{
    repositories::{
        PortalPasswordResetRepository, PortalRepository, RealityPortalRepository,
        UnifiedPortalError, UnifiedPortalUserRepo,
    },
    DbPool,
};

use crate::handlers::inquiries::InquiriesHandler;
use crate::routes::sso::{OAuthTokens, PendingSsoSession, SessionInfo, SsoUserInfo};

/// Portal session lifetime — the single source of truth for how long a portal
/// session stays valid. Every representation of the TTL derives from this one
/// value so they can never drift apart: the session-row `expires_at`, the
/// session JWT `exp` claim, the `portal_session` cookie `Max-Age`, and the
/// `expires_in` / `expires_at` fields reported to clients.
pub const PORTAL_SESSION_TTL_DAYS: i64 = 7;

/// [`PORTAL_SESSION_TTL_DAYS`] expressed in seconds — for the session cookie
/// `Max-Age` and the OAuth-style `expires_in` response fields.
pub const PORTAL_SESSION_TTL_SECONDS: i64 = PORTAL_SESSION_TTL_DAYS * 24 * 60 * 60;

/// [`PORTAL_SESSION_TTL_DAYS`] as a [`chrono::Duration`], for computing the
/// absolute expiry of a session (`Utc::now() + portal_session_ttl()`).
pub fn portal_session_ttl() -> chrono::Duration {
    chrono::Duration::days(PORTAL_SESSION_TTL_DAYS)
}

/// Application configuration.
#[derive(Clone, Debug)]
pub struct AppConfig {
    /// PM OAuth authorize URL
    pub pm_oauth_authorize_url: String,
    /// PM OAuth token URL
    pub pm_oauth_token_url: String,
    /// PM userinfo URL
    pub pm_userinfo_url: String,
    /// PM token introspection URL
    pub pm_introspect_url: String,
    /// PM OAuth client ID
    pub pm_client_id: String,
    /// PM OAuth client secret
    pub pm_client_secret: String,
    /// SSO callback URL (this server)
    pub sso_callback_url: String,
    /// JWT secret for session tokens
    pub jwt_secret: String,
    /// PM API health check URL (Epic 104.1)
    pub pm_api_health_url: String,
    /// Allowlist of post-SSO redirect origins (`scheme://host[:port]`).
    ///
    /// Loaded from `ALLOWED_REDIRECT_ORIGINS` (comma-separated). `None` means
    /// no client-supplied `redirect_uri` is accepted at all — handlers must
    /// fall back to a hard-coded safe path (e.g. `"/"`). Empty list also
    /// rejects everything.
    pub allowed_redirect_origins: Option<Vec<String>>,
}

impl AppConfig {
    /// Load configuration from environment variables.
    pub fn from_env() -> Self {
        let pm_api_base = std::env::var("PM_API_URL")
            .unwrap_or_else(|_| "http://localhost:8080".to_string())
            .trim_end_matches('/')
            .to_string();
        Self {
            pm_oauth_authorize_url: std::env::var("PM_OAUTH_AUTHORIZE_URL")
                .unwrap_or_else(|_| format!("{}/api/v1/oauth/authorize", pm_api_base)),
            pm_oauth_token_url: std::env::var("PM_OAUTH_TOKEN_URL")
                .unwrap_or_else(|_| format!("{}/api/v1/oauth/token", pm_api_base)),
            pm_userinfo_url: std::env::var("PM_USERINFO_URL")
                .unwrap_or_else(|_| format!("{}/api/v1/oauth/userinfo", pm_api_base)),
            pm_introspect_url: std::env::var("PM_INTROSPECT_URL")
                .unwrap_or_else(|_| format!("{}/api/v1/oauth/introspect", pm_api_base)),
            pm_client_id: std::env::var("PM_CLIENT_ID")
                .unwrap_or_else(|_| "reality-portal".to_string()),
            pm_client_secret: {
                // SECURITY: PM_CLIENT_SECRET must be set in production. Fallback is only
                // permitted when RUST_ENV=development to support local development.
                let is_development = std::env::var("RUST_ENV").unwrap_or_default() == "development";
                std::env::var("PM_CLIENT_SECRET").unwrap_or_else(|_| {
                    if is_development {
                        tracing::warn!(
                            "PM_CLIENT_SECRET not set, using development default (DEVELOPMENT MODE ONLY)"
                        );
                        "reality-portal-dev-secret-do-not-use-in-production".to_string()
                    } else {
                        panic!(
                            "PM_CLIENT_SECRET environment variable is required in non-development environments. \
                             Set RUST_ENV=development to use the dev default."
                        );
                    }
                })
            },
            sso_callback_url: std::env::var("SSO_CALLBACK_URL")
                .unwrap_or_else(|_| "http://localhost:8081/api/v1/sso/callback".to_string()),
            jwt_secret: {
                // SECURITY: JWT secret validation with strict production requirements
                let is_development = std::env::var("RUST_ENV").unwrap_or_default() == "development";
                let secret = std::env::var("JWT_SECRET").unwrap_or_else(|_| {
                    if is_development {
                        tracing::warn!(
                            "JWT_SECRET not set, using development default (DEVELOPMENT MODE ONLY)"
                        );
                        "development-secret-key-that-is-at-least-64-characters-long-for-testing".to_string()
                    } else {
                        panic!("JWT_SECRET environment variable is required. Set RUST_ENV=development to use dev defaults.");
                    }
                });

                // SECURITY: Validate secret strength
                if secret.len() < 32 {
                    panic!("JWT_SECRET must be at least 32 characters long for minimum security");
                }
                if !is_development && secret.len() < 64 {
                    tracing::warn!(
                        "JWT_SECRET is {} characters (minimum 64 recommended for production security)",
                        secret.len()
                    );
                }
                secret
            },
            // Default points at api-server's deep readiness, not its
            // shallow liveness. Reality-server's own readiness wants the
            // full picture for the operator dashboard. Docker HEALTHCHECK
            // is unaffected — it still uses `/health`.
            pm_api_health_url: std::env::var("PM_API_HEALTH_URL")
                .unwrap_or_else(|_| format!("{}/readiness", pm_api_base)),
            // SECURITY: post-SSO redirect target allowlist. Origins are
            // compared as `scheme://host[:port]` exact-match strings.
            // Missing env var ⇒ `None` ⇒ all client-supplied redirect_uris
            // are rejected (handlers fall back to "/"). This is the safe
            // default — operators must opt in to redirecting back to the
            // web/mobile app origins.
            allowed_redirect_origins: std::env::var("ALLOWED_REDIRECT_ORIGINS").ok().map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().trim_end_matches('/').to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            }),
        }
    }
}

/// User service for managing portal users (database-backed).
///
/// N1: SSO upsert dual-writes via [`UnifiedPortalUserRepo`] so the
/// authoritative `users` row is created/updated alongside the legacy
/// `portal_users` row. Email collisions with non-public principals are
/// REFUSED (queued in `user_merge_collisions` for review) — never silently
/// merged. This matches the Phase 2 merge migration's contract for the
/// historical-data path; it now applies to forward-going SSO sign-ins too.
#[derive(Clone)]
pub struct UserService {
    repo: PortalRepository,
    unified: UnifiedPortalUserRepo,
}

impl UserService {
    /// Create a new user service with database repository.
    pub fn new(pool: DbPool) -> Self {
        Self {
            repo: PortalRepository::new(pool.clone()),
            unified: UnifiedPortalUserRepo::new(pool),
        }
    }

    /// Create or update a portal user from SSO user info.
    ///
    /// Phase 6: `portal_users` has been dropped (migration 00148). The unified
    /// write now goes only to `users`; `find_user_by_id` reads from `users` too.
    pub async fn upsert_sso_user(
        &self,
        info: &SsoUserInfo,
    ) -> Result<db::models::portal::PortalUser, anyhow::Error> {
        let pm_user_id = uuid::Uuid::parse_str(&info.user_id)
            .map_err(|e| anyhow::anyhow!("Invalid PM user ID: {}", e))?;

        match self
            .unified
            .sso_upsert("pm_sso", Some(pm_user_id), &info.email, &info.name)
            .await
        {
            Ok(user) => {
                // Optionally update profile_image_url if supplied by the IdP.
                if let Some(avatar) = info.avatar_url.as_deref() {
                    let _ = self
                        .repo
                        .update_user(
                            user.id,
                            db::models::UpdatePortalUser {
                                name: None,
                                profile_image_url: Some(avatar.to_string()),
                                locale: None,
                            },
                        )
                        .await;
                }
                // Re-read through PortalRepository (now reads from users) to
                // get the PortalUser-shaped response expected by callers.
                let portal_user = self
                    .repo
                    .find_user_by_id(user.id)
                    .await
                    .map_err(|e| anyhow::anyhow!("Database error: {}", e))?
                    .ok_or_else(|| {
                        anyhow::anyhow!("upsert succeeded but users row not found immediately")
                    })?;
                Ok(portal_user)
            }
            Err(UnifiedPortalError::Collision { existing_user_id }) => {
                Err(anyhow::anyhow!(
                    "SSO upsert refused: email (hash {}) already belongs to non-public principal {} (collision queued)",
                    common::email_log_hash(&info.email),
                    existing_user_id
                ))
            }
            Err(UnifiedPortalError::Db(e)) => Err(anyhow::anyhow!("Database error: {}", e)),
        }
    }

    /// Get portal user by PM user ID.
    pub async fn get_by_pm_id(&self, pm_user_id: &str) -> Option<db::models::portal::PortalUser> {
        let pm_user_uuid = uuid::Uuid::parse_str(pm_user_id).ok()?;
        self.repo
            .find_user_by_pm_id(pm_user_uuid)
            .await
            .ok()
            .flatten()
    }

    /// Get portal user by email.
    pub async fn get_by_email(&self, email: &str) -> Option<db::models::portal::PortalUser> {
        self.repo.find_user_by_email(email).await.ok().flatten()
    }
}

/// Outcome of a session-service lookup (`get_session` / `refresh_session`),
/// split so the SSO HTTP handlers can respond with the right status class.
///
/// Collapsing every failure to `401 Unauthorized` (the previous behaviour)
/// meant a transient database/infrastructure error logged out every holder of
/// a *valid* session and forced mass re-authentication across the portal.
/// Distinguishing a genuinely missing/expired session from a backend failure
/// lets handlers map the former to `401` and the latter to a `500`-class error
/// — which a client retries instead of re-authenticating.
#[derive(Debug)]
pub enum SessionLookupError {
    /// The session, or the user it points at, does not exist or has expired —
    /// a genuine authentication failure (`401`).
    NotFound,
    /// A backend/infrastructure failure (e.g. the database is unreachable).
    /// The session's validity is unknown, so this must surface as a
    /// `500`-class error rather than silently invalidating the session.
    Backend(anyhow::Error),
}

impl std::fmt::Display for SessionLookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(f, "session not found or expired"),
            Self::Backend(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SessionLookupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotFound => None,
            Self::Backend(e) => Some(e.as_ref()),
        }
    }
}

/// Session service for managing user sessions (database-backed).
///
/// Sessions are stored in the database for persistence across restarts
/// and horizontal scaling. Tokens are hashed with SHA-256 before storage.
#[derive(Clone)]
pub struct SessionService {
    repo: PortalRepository,
    jwt_secret: String,
}

impl SessionService {
    /// Create a new session service with database repository.
    pub fn new(pool: DbPool, jwt_secret: String) -> Self {
        Self {
            repo: PortalRepository::new(pool),
            jwt_secret,
        }
    }

    /// Hash a session token for storage (SHA-256).
    fn hash_token(token: &str) -> String {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(token.as_bytes());
        hex::encode(hash)
    }

    /// Create a new session for a user after SSO login.
    pub async fn create_session(
        &self,
        user_id: uuid::Uuid,
        _tokens: &OAuthTokens,
    ) -> Result<String, anyhow::Error> {
        let session_token = self.generate_session_token(user_id)?;
        let token_hash = Self::hash_token(&session_token);
        let expires_at = chrono::Utc::now() + portal_session_ttl();

        self.repo
            .create_session(user_id, &token_hash, expires_at)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to create session: {}", e))?;

        Ok(session_token)
    }

    /// Create a session for mobile SSO (without PM tokens).
    pub async fn create_mobile_session(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<String, anyhow::Error> {
        let session_token = self.generate_session_token(user_id)?;
        let token_hash = Self::hash_token(&session_token);
        let expires_at = chrono::Utc::now() + portal_session_ttl();

        self.repo
            .create_session(user_id, &token_hash, expires_at)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to create mobile session: {}", e))?;

        Ok(session_token)
    }

    /// Get session info by token.
    ///
    /// A missing/expired session (or missing user) is a [`SessionLookupError::NotFound`]
    /// (`401`); a database/infrastructure failure is a [`SessionLookupError::Backend`]
    /// (`500`). The two must stay distinct so a transient DB error does not get
    /// reported to the client as "not authenticated" and trigger needless re-auth.
    pub async fn get_session(&self, token: &str) -> Result<SessionInfo, SessionLookupError> {
        let token_hash = Self::hash_token(token);

        // Get session from database
        let session = self
            .repo
            .find_session_by_token_hash(&token_hash)
            .await
            .map_err(|e| SessionLookupError::Backend(anyhow::anyhow!("Database error: {}", e)))?
            .ok_or(SessionLookupError::NotFound)?;

        // Get user info
        let user = self
            .repo
            .find_user_by_id(session.user_id)
            .await
            .map_err(|e| SessionLookupError::Backend(anyhow::anyhow!("Database error: {}", e)))?
            .ok_or(SessionLookupError::NotFound)?;

        Ok(SessionInfo {
            user_id: session.user_id,
            email: user.email,
            name: user.name,
            expires_at: session.expires_at,
        })
    }

    /// Refresh session (extend expiry).
    ///
    /// Like [`Self::get_session`], a missing/expired session (or missing user)
    /// is a [`SessionLookupError::NotFound`] (`401`) while a database/
    /// infrastructure failure is a [`SessionLookupError::Backend`] (`500`).
    pub async fn refresh_session(&self, token: &str) -> Result<SessionInfo, SessionLookupError> {
        let token_hash = Self::hash_token(token);
        let new_expires_at = chrono::Utc::now() + portal_session_ttl();

        let session = self
            .repo
            .refresh_session(&token_hash, new_expires_at)
            .await
            .map_err(|e| SessionLookupError::Backend(anyhow::anyhow!("Database error: {}", e)))?
            .ok_or(SessionLookupError::NotFound)?;

        // Get user info
        let user = self
            .repo
            .find_user_by_id(session.user_id)
            .await
            .map_err(|e| SessionLookupError::Backend(anyhow::anyhow!("Database error: {}", e)))?
            .ok_or(SessionLookupError::NotFound)?;

        Ok(SessionInfo {
            user_id: session.user_id,
            email: user.email,
            name: user.name,
            expires_at: session.expires_at,
        })
    }

    /// Invalidate a session (logout).
    pub async fn invalidate_session(&self, token: &str) -> Result<(), anyhow::Error> {
        let token_hash = Self::hash_token(token);
        self.repo
            .delete_session(&token_hash)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to invalidate session: {}", e))?;
        Ok(())
    }

    /// Revoke every session of `user_id` except the one identified by
    /// `keep_token` (the caller's current session), e.g. after a password
    /// change. With `keep_token = None` all of the user's sessions are revoked.
    pub async fn invalidate_other_sessions(
        &self,
        user_id: uuid::Uuid,
        keep_token: Option<&str>,
    ) -> Result<u64, anyhow::Error> {
        let keep_hash = keep_token.map(Self::hash_token);
        // SAFETY: intentionally cross-tenant — `portal_sessions` is a global
        // identity table keyed by the portal user id (same scope as
        // `PortalRepository::delete_user_sessions`).
        let result = sqlx::query(
            "DELETE FROM portal_sessions \
             WHERE user_id = $1 AND ($2::text IS NULL OR token_hash <> $2)",
        )
        .bind(user_id)
        .bind(keep_hash)
        .execute(self.repo.pool())
        .await
        .map_err(|e| anyhow::anyhow!("Failed to invalidate sessions: {}", e))?;
        Ok(result.rows_affected())
    }

    /// Clean up expired sessions (call periodically).
    pub async fn cleanup_expired_sessions(&self) -> Result<u64, anyhow::Error> {
        self.repo
            .cleanup_expired_sessions()
            .await
            .map_err(|e| anyhow::anyhow!("Failed to cleanup sessions: {}", e))
    }

    fn generate_session_token(&self, user_id: uuid::Uuid) -> Result<String, anyhow::Error> {
        use jsonwebtoken::{encode, EncodingKey, Header};
        use serde::{Deserialize, Serialize};

        // Phase 2 token shape: { sub, kind, iat, exp }. The `kind` claim is
        // informational only — `RequestPrincipal` re-derives `principal_kind`
        // from the trusted `users` table on every request (defense for leaks
        // #8 and #11). We still emit it so a future client/tooling can
        // discriminate public vs staff tokens by inspection without a DB
        // round-trip; servers must NEVER trust it.
        #[derive(Serialize, Deserialize)]
        struct Claims {
            sub: String,
            kind: &'static str,
            exp: i64,
            iat: i64,
        }

        let now = chrono::Utc::now();
        let claims = Claims {
            sub: user_id.to_string(),
            kind: "public",
            exp: (now + portal_session_ttl()).timestamp(),
            iat: now.timestamp(),
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(self.jwt_secret.as_bytes()),
        )?;

        Ok(token)
    }
}

/// SSO token service for mobile deep-link flow.
///
/// ## Durability (issue #820, P1 — deliberate follow-up)
///
/// Tokens live in an in-process `Mutex<HashMap>`, so they are **not durable
/// across reality-server instances**. The mobile deep-link flow therefore
/// requires the `/sso/mobile/token` mint and the `/sso/mobile/validate`
/// redeem to hit the same instance (sticky routing). Migrating to a shared
/// store (Redis) is tracked as a follow-up; reality-server has no Redis
/// dependency today, so adding one is out of scope for the #820 security
/// review. The security properties below hold regardless of durability:
///
/// - **One-time use:** `validate_and_consume_token` removes the entry before
///   returning it, so a token can be redeemed at most once.
/// - **Short TTL:** tokens are minted with a 5-minute lifetime and rejected
///   past `expires_at`.
/// - **Unforgeable:** the token value is a random v4 UUID.
#[derive(Clone)]
pub struct SsoTokenService {
    // Short-lived tokens for mobile SSO
    tokens: Arc<Mutex<HashMap<String, MobileSsoToken>>>,
}

#[derive(Clone, Debug)]
struct MobileSsoToken {
    user_info: SsoUserInfo,
    expires_at: chrono::DateTime<chrono::Utc>,
}

impl Default for SsoTokenService {
    fn default() -> Self {
        Self::new()
    }
}

impl SsoTokenService {
    pub fn new() -> Self {
        Self {
            tokens: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Create a short-lived mobile SSO token.
    pub async fn create_mobile_token(
        &self,
        user_info: &SsoUserInfo,
        duration: chrono::Duration,
    ) -> Result<String, anyhow::Error> {
        let token = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now();
        let expires_at = now + duration;

        let mut tokens = self.tokens.lock().await;
        // Amortized eviction (issue #820): tokens that are minted but never
        // redeemed (abandoned deep-links, replay probes) would otherwise
        // accumulate in the map forever, since `validate_and_consume_token`
        // only removes a token when it is actually presented. Sweep expired
        // entries on every mint so the map stays bounded by the number of
        // *live* (<= 5-minute-old) tokens rather than total tokens ever issued.
        tokens.retain(|_, t| t.expires_at >= now);
        tokens.insert(
            token.clone(),
            MobileSsoToken {
                user_info: user_info.clone(),
                expires_at,
            },
        );

        Ok(token)
    }

    /// Validate and consume a mobile SSO token (one-time use).
    pub async fn validate_and_consume_token(
        &self,
        token: &str,
    ) -> Result<SsoUserInfo, anyhow::Error> {
        let mut tokens = self.tokens.lock().await;
        let sso_token = tokens
            .remove(token)
            .ok_or_else(|| anyhow::anyhow!("Invalid or expired token"))?;

        if sso_token.expires_at < chrono::Utc::now() {
            return Err(anyhow::anyhow!("Token expired"));
        }

        Ok(sso_token.user_info)
    }

    /// Number of tokens currently held (live + not-yet-swept expired).
    ///
    /// Test/observability helper — lets callers assert the store does not grow
    /// unboundedly across mints (issue #820 eviction regression test).
    #[cfg(test)]
    pub(crate) async fn len(&self) -> usize {
        self.tokens.lock().await.len()
    }
}

// ==================== Epic 104: Caching Infrastructure ====================

/// PM API health check result (Story 104.1).
#[derive(Clone, Debug)]
pub struct PmApiHealthResult {
    /// Health status from PM API
    pub status: String,
    /// Response latency in milliseconds
    pub latency_ms: u64,
    /// PM API version
    pub version: Option<String>,
    /// When the check was performed
    pub checked_at: Instant,
    /// Error message if unhealthy
    pub error: Option<String>,
}

/// Cached health check with TTL (Story 104.1).
#[derive(Clone, Debug)]
pub struct CachedHealthCheck {
    /// The health check result
    pub result: PmApiHealthResult,
    /// When the cache entry expires
    pub expires_at: Instant,
}

/// SSO token validation cache entry (Story 104.2).
#[derive(Clone, Debug)]
pub struct CachedTokenValidation {
    /// Whether the token is valid/active
    pub active: bool,
    /// Subject (user ID) from token
    pub sub: Option<String>,
    /// Token scope
    pub scope: Option<String>,
    /// When the cache entry expires
    pub expires_at: Instant,
}

/// Cache metrics for monitoring (Story 104.2).
#[derive(Clone, Debug, Default)]
pub struct CacheMetrics {
    /// Total cache hits
    pub hits: u64,
    /// Total cache misses
    pub misses: u64,
    /// Total evictions (expired entries)
    pub evictions: u64,
}

/// Health check cache service (Story 104.1).
#[derive(Clone)]
pub struct HealthCheckCache {
    /// Cached PM API health result
    cache: Arc<RwLock<Option<CachedHealthCheck>>>,
    /// Cache TTL in seconds (default: 30)
    ttl_seconds: u64,
    /// Cache metrics
    metrics: Arc<RwLock<CacheMetrics>>,
}

impl Default for HealthCheckCache {
    fn default() -> Self {
        Self::new(30) // 30 second default TTL
    }
}

impl HealthCheckCache {
    /// Create a new health check cache with specified TTL.
    pub fn new(ttl_seconds: u64) -> Self {
        Self {
            cache: Arc::new(RwLock::new(None)),
            ttl_seconds,
            metrics: Arc::new(RwLock::new(CacheMetrics::default())),
        }
    }

    /// Get cached health check if valid.
    pub async fn get(&self) -> Option<PmApiHealthResult> {
        let cache = self.cache.read().await;
        if let Some(cached) = cache.as_ref() {
            if Instant::now() < cached.expires_at {
                let mut metrics = self.metrics.write().await;
                metrics.hits += 1;
                return Some(cached.result.clone());
            }
            // Entry expired
            drop(cache);
            let mut metrics = self.metrics.write().await;
            metrics.evictions += 1;
        } else {
            let mut metrics = self.metrics.write().await;
            metrics.misses += 1;
        }
        None
    }

    /// Store health check result in cache.
    pub async fn set(&self, result: PmApiHealthResult) {
        let mut cache = self.cache.write().await;
        *cache = Some(CachedHealthCheck {
            result,
            expires_at: Instant::now() + Duration::from_secs(self.ttl_seconds),
        });
    }

    /// Get cache metrics.
    pub async fn get_metrics(&self) -> CacheMetrics {
        self.metrics.read().await.clone()
    }

    /// Clear the cache.
    pub async fn clear(&self) {
        let mut cache = self.cache.write().await;
        *cache = None;
    }
}

/// SSO token validation cache service (Story 104.2).
#[derive(Clone)]
pub struct TokenValidationCache {
    /// Cached token validations (token hash -> validation result)
    cache: Arc<RwLock<HashMap<String, CachedTokenValidation>>>,
    /// Cache TTL in seconds (default: 60)
    ttl_seconds: u64,
    /// Maximum cache entries
    max_entries: usize,
    /// Cache metrics
    metrics: Arc<RwLock<CacheMetrics>>,
}

impl Default for TokenValidationCache {
    fn default() -> Self {
        Self::new(60, 10000) // 60 second TTL, 10000 max entries
    }
}

impl TokenValidationCache {
    /// Create a new token validation cache.
    pub fn new(ttl_seconds: u64, max_entries: usize) -> Self {
        Self {
            cache: Arc::new(RwLock::new(HashMap::new())),
            ttl_seconds,
            max_entries,
            metrics: Arc::new(RwLock::new(CacheMetrics::default())),
        }
    }

    /// Hash a token for cache key (avoid storing raw tokens).
    fn hash_token(token: &str) -> String {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(token.as_bytes());
        hex::encode(hash)
    }

    /// Get cached token validation if valid.
    pub async fn get(&self, token: &str) -> Option<CachedTokenValidation> {
        let token_hash = Self::hash_token(token);
        let cache = self.cache.read().await;

        if let Some(cached) = cache.get(&token_hash) {
            if Instant::now() < cached.expires_at {
                let mut metrics = self.metrics.write().await;
                metrics.hits += 1;
                return Some(cached.clone());
            }
        }

        drop(cache);
        let mut metrics = self.metrics.write().await;
        metrics.misses += 1;
        None
    }

    /// Store token validation result in cache.
    ///
    /// `token_exp` is the token's own expiry (RFC 7662 `exp`, seconds since the
    /// Unix epoch) when the PM introspection response carried one. The entry's
    /// lifetime is bounded by `min(ttl, token_exp - now)` so a cache hit can
    /// never outlive the token — closing the stale-auth acceptance window where a
    /// token revoked/expired upstream was still treated as `active` for the full
    /// TTL (code-review finding: SSO token cache ignores `exp`). When `token_exp`
    /// is absent the default TTL applies unchanged.
    pub async fn set(
        &self,
        token: &str,
        active: bool,
        sub: Option<String>,
        scope: Option<String>,
        token_exp: Option<i64>,
    ) {
        let token_hash = Self::hash_token(token);
        let mut cache = self.cache.write().await;

        // Evict expired entries if cache is full
        if cache.len() >= self.max_entries {
            let now = Instant::now();
            let expired_keys: Vec<String> = cache
                .iter()
                .filter(|(_, v)| v.expires_at < now)
                .map(|(k, _)| k.clone())
                .collect();

            let mut metrics = self.metrics.write().await;
            metrics.evictions += expired_keys.len() as u64;
            drop(metrics);

            for key in expired_keys {
                cache.remove(&key);
            }

            // If still full after eviction, evict the entries closest to expiry.
            //
            // `HashMap` iteration order is non-deterministic, so the previous
            // `cache.iter().take(n)` evicted an ARBITRARY set of entries — it
            // could drop a token that is still live and valid for almost the
            // full TTL while leaving a near-dead one in place (code-review
            // finding: token cache evicts an arbitrary entry). Select the
            // victims deterministically by soonest `expires_at` instead, so the
            // entries with the least remaining useful lifetime go first and a
            // long-lived entry is never collaterally dropped ahead of a
            // near-expired one.
            if cache.len() >= self.max_entries {
                let entries_to_remove = cache.len() - self.max_entries + 1;
                let mut candidates: Vec<(String, Instant)> = cache
                    .iter()
                    .map(|(k, v)| (k.clone(), v.expires_at))
                    .collect();
                // Soonest-to-expire first; ties broken by key for a total,
                // reproducible order.
                candidates.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
                let evicted = entries_to_remove.min(candidates.len());
                for (key, _) in candidates.into_iter().take(entries_to_remove) {
                    cache.remove(&key);
                }

                let mut metrics = self.metrics.write().await;
                metrics.evictions += evicted as u64;
            }
        }

        // Bound the entry TTL by the token's own expiry when the introspection
        // response carried one, so a cache hit can never outlive the token. An
        // already-expired `exp` clamps to a zero-length TTL, so the entry is
        // effectively never served (code-review finding: SSO token cache ignores
        // `exp`). Absent `exp` keeps the default TTL.
        let mut ttl = Duration::from_secs(self.ttl_seconds);
        if let Some(exp) = token_exp {
            let now_unix = chrono::Utc::now().timestamp();
            let secs_until_exp = exp.saturating_sub(now_unix).max(0) as u64;
            ttl = ttl.min(Duration::from_secs(secs_until_exp));
        }

        cache.insert(
            token_hash,
            CachedTokenValidation {
                active,
                sub,
                scope,
                expires_at: Instant::now() + ttl,
            },
        );
    }

    /// Invalidate a cached token.
    pub async fn invalidate(&self, token: &str) {
        let token_hash = Self::hash_token(token);
        let mut cache = self.cache.write().await;
        cache.remove(&token_hash);
    }

    /// Get cache metrics.
    pub async fn get_metrics(&self) -> CacheMetrics {
        self.metrics.read().await.clone()
    }

    /// Get cache size.
    pub async fn size(&self) -> usize {
        self.cache.read().await.len()
    }

    /// Clear the cache.
    pub async fn clear(&self) {
        let mut cache = self.cache.write().await;
        cache.clear();
    }
}

/// Default attempt budget for the idempotent PM health probe (1 initial try +
/// retries). The `/readiness` probe is a side-effect-free `GET`, so a transient
/// transport blip or a retryable upstream status (5xx / 429) is safe to re-issue
/// — without this a single dropped packet pins the 30 s health cache (see
/// [`HealthCheckCache`]) to "unhealthy" for the whole TTL. Kept small so a
/// genuine PM outage still fails fast rather than multiplying the request
/// timeout.
pub const PM_API_HEALTH_MAX_ATTEMPTS: u32 = 2;

/// Base backoff between PM health-probe attempts; doubles per retry
/// (`base * 2^(attempt-1)`). Short on purpose — this is a liveness probe, not a
/// user-facing call — so a one-retry recovery adds only a small, bounded delay.
pub const PM_API_HEALTH_RETRY_BACKOFF: Duration = Duration::from_millis(100);

/// Per-attempt outcome of the health probe: whether re-issuing the idempotent
/// `GET` could plausibly change the verdict.
enum HealthProbeOutcome {
    /// Terminal — a definitive verdict (success, a 2xx with an unparseable body,
    /// or a non-retryable 4xx). Re-issuing would not help, so stop.
    Done(PmApiHealthResult),
    /// Transient — a transport failure or a retryable upstream status
    /// (5xx / 429). Safe to re-issue because the probe is side-effect free.
    Retryable(PmApiHealthResult),
}

/// HTTP client for PM API communication (Story 104.1).
#[derive(Clone)]
pub struct PmApiClient {
    /// HTTP client
    client: reqwest::Client,
    /// Health check URL
    health_url: String,
    /// Attempt budget for [`Self::check_health`] (1 = no retry).
    max_attempts: u32,
    /// Base backoff between health-probe attempts (doubles per retry).
    retry_backoff: Duration,
}

impl PmApiClient {
    /// Create a new PM API client with the default retry policy
    /// ([`PM_API_HEALTH_MAX_ATTEMPTS`] / [`PM_API_HEALTH_RETRY_BACKOFF`]).
    ///
    /// Returns `Err` if the HTTP client fails to build (e.g. the TLS backend
    /// fails to initialize). The error is propagated to the caller — and from
    /// there to process startup — instead of panicking via `.expect(...)`, so a
    /// bad environment produces a clean, logged startup failure rather than an
    /// unwind through `main`.
    pub fn new(health_url: String, timeout_seconds: u64) -> Result<Self, reqwest::Error> {
        Self::new_with_retry(
            health_url,
            timeout_seconds,
            PM_API_HEALTH_MAX_ATTEMPTS,
            PM_API_HEALTH_RETRY_BACKOFF,
        )
    }

    /// [`Self::new`] with an explicit retry policy — the seam the unit tests use
    /// to exercise retry/backoff behaviour with a short bound instead of the
    /// defaults. `max_attempts` is clamped to at least 1 (an attempt budget of 0
    /// would never issue a request).
    pub fn new_with_retry(
        health_url: String,
        timeout_seconds: u64,
        max_attempts: u32,
        retry_backoff: Duration,
    ) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_seconds))
            .build()?;

        Ok(Self {
            client,
            health_url,
            max_attempts: max_attempts.max(1),
            retry_backoff,
        })
    }

    /// Check PM API health, retrying the idempotent probe on transient failures.
    ///
    /// Each attempt enforces the client's request timeout. A transport failure
    /// (connect refused / DNS / TLS / timeout) or a retryable upstream status
    /// (5xx / 429) is retried up to [`Self::max_attempts`] with exponential
    /// backoff; a success, a 2xx with an unparseable body, or a non-retryable
    /// 4xx is returned immediately. The returned `latency_ms` covers the whole
    /// probe (including any retries), so the operator dashboard reflects the
    /// real wall-clock cost of the check.
    pub async fn check_health(&self) -> PmApiHealthResult {
        let start = Instant::now();

        for attempt in 1..=self.max_attempts {
            match self.probe_once(start).await {
                HealthProbeOutcome::Done(result) => return result,
                HealthProbeOutcome::Retryable(result) => {
                    if attempt >= self.max_attempts {
                        return result;
                    }
                    // Exponential backoff: base * 2^(attempt-1).
                    let backoff = self
                        .retry_backoff
                        .saturating_mul(2u32.saturating_pow(attempt - 1));
                    tokio::time::sleep(backoff).await;
                }
            }
        }

        // Unreachable: the loop runs at least once (max_attempts >= 1) and every
        // branch of the match either returns or continues to the next iteration;
        // the final iteration's Retryable arm returns. Kept as a defensive
        // fallback so the function is total.
        PmApiHealthResult {
            status: "unhealthy".to_string(),
            latency_ms: start.elapsed().as_millis() as u64,
            version: None,
            checked_at: Instant::now(),
            error: Some("health probe exhausted attempts".to_string()),
        }
    }

    /// Issue a single health probe and classify whether re-issuing it could
    /// change the verdict. `start` is the overall probe start so the reported
    /// latency spans all attempts.
    async fn probe_once(&self, start: Instant) -> HealthProbeOutcome {
        match self.client.get(&self.health_url).send().await {
            Ok(response) => {
                let latency_ms = start.elapsed().as_millis() as u64;
                let status = response.status();

                if status.is_success() {
                    // Try to parse the health response
                    match response.json::<serde_json::Value>().await {
                        Ok(json) => {
                            let status = json
                                .get("status")
                                .and_then(|v| v.as_str())
                                .unwrap_or("unknown")
                                .to_string();
                            let version = json
                                .get("version")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());

                            HealthProbeOutcome::Done(PmApiHealthResult {
                                status,
                                latency_ms,
                                version,
                                checked_at: Instant::now(),
                                error: None,
                            })
                        }
                        // The endpoint answered 2xx; a parse failure won't be
                        // fixed by re-issuing — treat as a terminal soft-degrade.
                        Err(e) => HealthProbeOutcome::Done(PmApiHealthResult {
                            status: "degraded".to_string(),
                            latency_ms,
                            version: None,
                            checked_at: Instant::now(),
                            error: Some(format!("Failed to parse health response: {}", e)),
                        }),
                    }
                } else {
                    let result = PmApiHealthResult {
                        status: "unhealthy".to_string(),
                        latency_ms,
                        version: None,
                        checked_at: Instant::now(),
                        error: Some(format!("HTTP {}", status)),
                    };
                    // 5xx / 429 are transient server-side conditions worth
                    // retrying; a 4xx is a definitive upstream verdict that a
                    // retry cannot change.
                    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                    {
                        HealthProbeOutcome::Retryable(result)
                    } else {
                        HealthProbeOutcome::Done(result)
                    }
                }
            }
            Err(e) => {
                let latency_ms = start.elapsed().as_millis() as u64;
                // A transport failure on an idempotent GET (connect refused /
                // DNS / TLS / timeout) is safe to retry.
                HealthProbeOutcome::Retryable(PmApiHealthResult {
                    status: "unhealthy".to_string(),
                    latency_ms,
                    version: None,
                    checked_at: Instant::now(),
                    error: Some(format!("Connection failed: {}", e)),
                })
            }
        }
    }
}

/// Request timeout (headers + full body) for the PM OAuth/SSO HTTP client —
/// token exchange, userinfo, and introspection. This is the worst case a single
/// SSO call can block a reality-server request: a hung or slow PM endpoint is
/// abandoned after this long instead of blocking the caller indefinitely.
/// Sensible default for a same-datacenter PM API.
pub const PM_OAUTH_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Connect timeout for the PM OAuth/SSO HTTP client — a separate, tighter bound
/// on just the TCP+TLS handshake, so an unreachable PM host fails fast rather
/// than consuming the full request-timeout budget.
pub const PM_OAUTH_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Build the shared pooled HTTP client used for every PM OAuth/SSO outbound call
/// (token exchange, userinfo, introspection), with bounded request + connect
/// timeouts so a hung PM endpoint can never block an SSO request indefinitely.
///
/// A build failure (e.g. the TLS backend failing to initialize) is fatal: we
/// surface it as an `Err` rather than fall back to `reqwest::Client::default()`,
/// which is a **timeout-less** client and would silently reintroduce the
/// unbounded-hang bug this client exists to prevent. The error is propagated to
/// the caller (and from there to process startup) instead of panicking via
/// `.expect(...)`. Mirrors `PmApiClient::new`'s fail-fast.
pub fn build_pm_oauth_client() -> Result<reqwest::Client, reqwest::Error> {
    build_pm_oauth_client_with(PM_OAUTH_REQUEST_TIMEOUT, PM_OAUTH_CONNECT_TIMEOUT)
}

/// [`build_pm_oauth_client`] with explicit timeouts — the seam the unit tests use
/// to exercise the timeout behavior with a short bound instead of the default.
pub fn build_pm_oauth_client_with(
    request_timeout: Duration,
    connect_timeout: Duration,
) -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .timeout(request_timeout)
        .connect_timeout(connect_timeout)
        .build()
}

/// Application state shared across all handlers.
#[derive(Clone)]
pub struct AppState {
    /// Database connection pool
    pub db: DbPool,
    /// Portal repository for search, favorites, saved searches
    pub portal_repo: PortalRepository,
    /// Reality Portal Professional repository (agencies, realtors, inquiries)
    pub reality_portal_repo: RealityPortalRepository,
    /// Shared inquiries handler. The public anonymous POST routes
    /// (`send_contact_message`, `request_viewing`) create inquiries through
    /// this handler rather than the repository directly, so the best-effort
    /// realtor notification fires via the injected [`InquiryNotifier`] seam.
    /// Built with the env-selected notifier (SMTP or the logging stub) via [`InquiriesHandler::with_notifier`]
    /// until a real email/push transport is wired — swapping the notifier here
    /// is then the single change needed to light up delivery.
    pub inquiries_handler: InquiriesHandler,
    /// Portal password-reset token repository (UC-44.3)
    pub portal_password_reset_repo: PortalPasswordResetRepository,
    /// Password-reset email transport (UC-44.3). Selected from the environment:
    /// a real SMTP transport when `SMTP_*` is configured, otherwise a logging
    /// fallback that reports `is_configured() == false` so the request handler
    /// never falsely claims a reset link was delivered.
    pub password_reset_mailer: Arc<dyn crate::services::PasswordResetMailer>,
    /// Application configuration
    pub config: AppConfig,
    /// Pending PKCE SSO login sessions (the `sso_login` -> `sso_callback`
    /// OAuth-flow state), keyed by the server-generated session id threaded
    /// through the OAuth `state` param.
    ///
    /// ## Durability (code-review finding
    /// `code-review-reality-server-sso-pending-state-in-memory` — deliberate
    /// follow-up)
    ///
    /// Pending state lives in an in-process `Mutex<HashMap>`, so — exactly like
    /// the sibling [`SsoTokenService`] mobile-token store — it is **not durable
    /// across a reality-server restart and not shared across instances**. The
    /// web SSO flow therefore requires the `/sso/login` mint and the
    /// `/sso/callback` redeem to hit the same live instance (sticky routing);
    /// a restart or a callback routed to a different instance between the two
    /// legs makes the pending session absent.
    ///
    /// This degrades **gracefully**: an absent pending session is redeemed as
    /// `None` and `sso_callback` returns a clean, retryable `400 invalid_state`
    /// (the browser simply restarts the login) — never a panic, a `500`, or a
    /// security downgrade. The state held here is pre-authentication only (a
    /// PKCE verifier + the validated redirect target), so loss leaks nothing and
    /// cannot be used to forge a session; the login-CSRF binding is enforced
    /// separately via the `sso_state` browser cookie. This graceful-degradation
    /// contract is locked by a regression test (see `routes::sso::tests`,
    /// `sso_pending_state_tests`).
    ///
    /// Migrating this store to a shared backend (the Postgres `portal_*` tables
    /// that already back [`SessionService`], or Redis) so the flow survives a
    /// restart and works behind a non-sticky load balancer is tracked as the
    /// same deferred follow-up as the mobile-token store: reality-server has no
    /// Redis dependency today, and a Postgres-backed pending-session table is a
    /// schema/migration change out of scope for this correctness-guard task.
    ///
    /// [`SsoTokenService`]: crate::state::SsoTokenService
    /// [`SessionService`]: crate::state::SessionService
    pub sso_sessions: Arc<Mutex<HashMap<String, PendingSsoSession>>>,
    /// User service for portal users
    pub user_service: UserService,
    /// Session service for managing user sessions
    pub session_service: SessionService,
    /// SSO token service for mobile deep-link flow
    pub sso_token_service: SsoTokenService,
    /// PM API HTTP client (Epic 104.1)
    pub pm_api_client: PmApiClient,
    /// Shared pooled HTTP client for the PM OAuth/SSO calls (token exchange,
    /// userinfo, introspection). Built once with connect + request timeouts so
    /// the SSO handlers reuse one connection pool instead of constructing a
    /// fresh, timeout-less `reqwest::Client` per call (which pools nothing and
    /// can hang indefinitely if the PM endpoint stalls). `reqwest::Client` is
    /// internally `Arc`-backed, so cloning it out of `AppState` is cheap.
    pub pm_oauth_client: reqwest::Client,
    /// PM API health check cache (Epic 104.1)
    pub health_cache: HealthCheckCache,
    /// SSO token validation cache (Epic 104.2)
    pub token_cache: TokenValidationCache,
    /// Phase 1: Host-resolution cache shared with `host_tenant_middleware`.
    /// Holds the SAME `Arc` the middleware uses, so domain-management handlers
    /// can invalidate entries (e.g. after a domain is verified).
    pub tenant_resolution_cache: std::sync::Arc<api_core::middleware::TenantResolutionCache>,
    /// Phase 5.5: per-tenant rate limiter set shared with `host_tenant_middleware`.
    /// Holds the SAME `Arc` the middleware uses; admin handlers can install
    /// per-tenant overrides via `tenant_rate_limiters.set_override(org, rpm)`.
    pub tenant_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    /// Per-IP throttle for the UNAUTHENTICATED inquiry POST endpoints
    /// (`send_contact_message`, `request_viewing`). The per-tenant limiter
    /// above keys on a resolved org and therefore does not cover anonymous
    /// inquiry traffic, which persists rows and fires realtor notifications;
    /// this set keys on a hash of the client IP so an anonymous flood is
    /// answered with HTTP 429 (see `InquiriesHandler::rate_limit_result`).
    /// Default quota comes from `INQUIRY_RATE_LIMIT_RPM` (env override).
    ///
    /// Because the key space is attacker-influenced (rotating source IPs), the
    /// set is constructed **bounded** (`with_default_bounded`) so the map can
    /// never grow past `INQUIRY_RATE_LIMIT_MAX_IPS` entries — memory is capped
    /// inline on every insert, no background sweep task required.
    pub inquiry_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    /// Per-IP throttle for the UNAUTHENTICATED listing view beacon
    /// (`POST /api/v1/listings/{id}/view`, `routes::listings::record_view`).
    /// The beacon is anonymous and fires on every public page load, so without
    /// a throttle a single client can inflate a listing's view counter without
    /// bound (analytics poisoning) and hammer the existence query. Keyed on the
    /// same spoof-resistant client-IP hash the inquiry throttle uses
    /// (`routes::inquiries::client_ip_bucket`) but held in a SEPARATE set with a
    /// higher quota (`VIEW_RATE_LIMIT_RPM`): legitimate browsing produces far
    /// more views/minute than contact submissions, so the two must not share a
    /// budget. Bounded like the inquiry set so a rotating-IP flood can't grow
    /// the map without bound.
    pub view_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    /// Per-IP throttle for the UNAUTHENTICATED portal login endpoint
    /// (`POST /api/v1/users/login`, `routes::users::login`). Without it the
    /// endpoint accepts unbounded email/password attempts from one source,
    /// enabling offline-speed password guessing and credential-stuffing against
    /// the portal user population. Keyed on the SAME spoof-resistant client-IP
    /// hash the inquiry/view throttles use (`routes::inquiries::client_ip_bucket`)
    /// but held in a SEPARATE set with a deliberately low quota
    /// (`LOGIN_RATE_LIMIT_RPM`): a human mistyping a password retries a handful
    /// of times per minute, while a guessing bot needs far more. Bounded like the
    /// inquiry/view sets so a rotating-IP flood can't grow the map without bound.
    pub login_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    /// Per-IP throttle for the UNAUTHENTICATED price-map aggregation endpoint
    /// (`GET /api/v1/price-map`, `routes::price_map::get_price_map`). The endpoint
    /// is public and every cache MISS runs an expensive full-table double-CTE
    /// aggregation over `listings`. The in-process result cache bounds only
    /// *memory*: an anonymous caller rotating distinct query params (`city`,
    /// `property_type`, `mode`, `time_window`) produces a fresh cache key — hence
    /// a fresh full-table aggregation — on every request, so the cache never
    /// throttles the DB-CPU cost (unthrottled-aggregation DoS). Keyed on the SAME
    /// spoof-resistant client-IP hash the inquiry/view/login throttles use
    /// (`routes::inquiries::client_ip_bucket`) but held in a SEPARATE set with its
    /// own quota (`PRICE_MAP_RATE_LIMIT_RPM`) so expensive aggregations get a
    /// tighter budget than cheap anonymous traffic. Bounded like the sibling sets
    /// so a rotating-IP flood can't grow the map without bound.
    pub price_map_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    /// Per-IP throttle for the AUTHENTICATED article-comment POST endpoint
    /// (`POST /api/v1/articles/{slug}/comments`, `routes::articles::create_comment`).
    /// The endpoint is an authenticated *public-content write* (`PortalPrincipal`)
    /// that persists a row into `reality_article_comments`; its only guards were an
    /// empty-body check and a 5000-char cap, so a single authenticated portal
    /// account could flood an article with an unbounded stream of comments. Keyed on
    /// the SAME spoof-resistant client-IP hash the inquiry/view/login/price-map
    /// throttles use (`routes::inquiries::client_ip_bucket`) but held in a SEPARATE
    /// set with its own quota (`COMMENT_RATE_LIMIT_RPM`) so comment writes get their
    /// own budget. Bounded like the sibling sets so a rotating-IP flood can't grow
    /// the map without bound.
    pub comment_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    /// Number of trusted reverse-proxy hops in front of reality-server, used to
    /// pick a **spoof-resistant** client address out of `X-Forwarded-For` (the
    /// hop our own trusted proxy appended, counted from the right — see
    /// `routes::inquiries::client_ip_bucket`). Loaded from
    /// `INQUIRY_TRUSTED_PROXY_HOPS`, default 1 (a single reverse proxy).
    pub inquiry_trusted_proxy_hops: usize,
}

/// Default per-IP quota (requests/minute) for the anonymous inquiry POST
/// endpoints. Deliberately low — no legitimate visitor submits more than a
/// handful of contact/viewing requests per minute from one address, while a
/// spam/DB-exhaustion bot needs far more. Override with `INQUIRY_RATE_LIMIT_RPM`.
pub const INQUIRY_RATE_LIMIT_RPM: u32 = 12;

/// Hard cap on the number of distinct per-IP buckets held by the anonymous
/// inquiry limiter. Bounds memory against an attacker rotating source IPs:
/// once the map is full, inserting a new IP first reclaims TTL-expired buckets
/// and then evicts the oldest — the map never exceeds this many entries.
/// ~100k small entries is a few MB. Override with `INQUIRY_RATE_LIMIT_MAX_IPS`.
pub const INQUIRY_RATE_LIMIT_MAX_IPS: usize = 100_000;

/// Idle TTL for a per-IP inquiry bucket. Only needs to outlive the 1-minute
/// rate window; a few minutes lets bursts be counted while keeping the map
/// small. Buckets idle longer than this are reclaimed on the next insert.
pub const INQUIRY_RATE_LIMIT_IDLE_TTL: Duration = Duration::from_secs(300);

/// Default per-IP quota (requests/minute) for the anonymous listing view beacon
/// (`record_view`). Higher than the inquiry quota because a single visitor
/// legitimately views many listings per minute while browsing, whereas a
/// view-counter-poisoning bot replays the same listing far more often.
/// Override with `VIEW_RATE_LIMIT_RPM`.
pub const VIEW_RATE_LIMIT_RPM: u32 = 120;

/// Default per-IP quota (requests/minute) for the unauthenticated portal login
/// endpoint (`routes::users::login`). Deliberately low: a legitimate user
/// mistyping their password retries only a handful of times per minute, whereas
/// a password-guessing / credential-stuffing bot needs far more throughput to be
/// effective. This is the brute-force throttle, not a UX limit. Override with
/// `LOGIN_RATE_LIMIT_RPM`.
pub const LOGIN_RATE_LIMIT_RPM: u32 = 10;

/// Default per-IP quota (requests/minute) for the unauthenticated price-map
/// aggregation endpoint (`routes::price_map::get_price_map`). Each cache MISS
/// is a full-table double-CTE aggregation over `listings`, so this caps how
/// many *distinct* expensive aggregations one source IP can force per minute.
/// Comfortably above a legitimate visitor toggling the map's filters (mode /
/// property-type / time-window / city), while a distinct-key flood meant to
/// bypass the result cache and hammer the DB needs far more throughput.
/// Override with `PRICE_MAP_RATE_LIMIT_RPM`.
pub const PRICE_MAP_RATE_LIMIT_RPM: u32 = 60;

/// Default per-IP quota (requests/minute) for the authenticated article-comment
/// POST endpoint (`routes::articles::create_comment`). Deliberately low: a
/// legitimate reader posts only a handful of comments per minute, whereas an
/// authenticated account spamming an article needs far more throughput. This is
/// the flood throttle, not a UX limit. Override with `COMMENT_RATE_LIMIT_RPM`.
pub const COMMENT_RATE_LIMIT_RPM: u32 = 10;

impl AppState {
    /// Create a new AppState with database pool.
    pub fn new(
        db: DbPool,
        tenant_resolution_cache: std::sync::Arc<api_core::middleware::TenantResolutionCache>,
        tenant_rate_limiters: std::sync::Arc<api_core::middleware::TenantRateLimiterSet>,
    ) -> anyhow::Result<Self> {
        let portal_repo = PortalRepository::new(db.clone());
        let reality_portal_repo = RealityPortalRepository::new(db.clone());
        let portal_password_reset_repo = PortalPasswordResetRepository::new(db.clone());
        // UC-44.3: pick the reset email transport from the environment. Without
        // SMTP_* this returns a logging fallback (delivery disabled) so the
        // request handler can refuse to claim a link was sent in production.
        let password_reset_mailer = crate::services::build_password_reset_mailer();

        // Public inquiry POSTs go through this handler so the best-effort realtor
        // notification fires. `with_notifier` makes the transport injectable:
        // SMTP when `SMTP_*` is set (emails the inquirer when a realtor answers),
        // the logging stub otherwise.
        let inquiries_handler = InquiriesHandler::with_notifier(
            reality_portal_repo.clone(),
            crate::services::email::build_inquiry_notifier(reality_portal_repo.clone()),
        );
        let config = AppConfig::from_env();
        let jwt_secret = config.jwt_secret.clone();

        // Epic 104.1: Create PM API client for health checks. A builder failure
        // (e.g. TLS backend init) is surfaced as a startup error instead of a
        // panic, so a bad environment fails cleanly through `main`.
        let pm_api_client = PmApiClient::new(config.pm_api_health_url.clone(), 5)
            .context("failed to build PM API health-check HTTP client")?;

        // Shared pooled HTTP client for the SSO OAuth calls (exchange /
        // userinfo / introspect). Built once here so the three handlers reuse a
        // single connection pool and inherit bounded request + connect timeouts
        // (`PM_OAUTH_REQUEST_TIMEOUT` / `PM_OAUTH_CONNECT_TIMEOUT`), rather than
        // each spinning up a fresh, timeout-less `reqwest::Client::new()` per
        // request. `build_pm_oauth_client` fails fast on a builder error instead
        // of falling back to the timeout-less `reqwest::Client::default()`; the
        // error is propagated to startup rather than panicking.
        let pm_oauth_client =
            build_pm_oauth_client().context("failed to build PM OAuth/SSO HTTP client")?;

        // Epic 104.1: Health check cache with 30 second TTL
        let health_cache = HealthCheckCache::new(30);

        // Epic 104.2: Token validation cache with 60 second TTL, 10000 max entries
        let token_cache = TokenValidationCache::new(60, 10000);

        // Security fix: Use database-backed services for persistence
        let user_service = UserService::new(db.clone());
        let session_service = SessionService::new(db.clone(), jwt_secret);

        // Per-IP throttle for anonymous inquiry POSTs. Independent of the
        // per-tenant set: anonymous traffic has no resolved org to key on.
        let inquiry_rpm = std::env::var("INQUIRY_RATE_LIMIT_RPM")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(INQUIRY_RATE_LIMIT_RPM);
        // Bounded construction: the key space is a hash of the client IP, which
        // an attacker can rotate freely, so we MUST cap the map or it grows
        // without bound (memory-DoS). `with_default_bounded` evicts inline.
        let inquiry_max_ips = std::env::var("INQUIRY_RATE_LIMIT_MAX_IPS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(INQUIRY_RATE_LIMIT_MAX_IPS);
        let inquiry_rate_limiters = Arc::new(
            api_core::middleware::TenantRateLimiterSet::with_default_bounded(
                inquiry_rpm,
                INQUIRY_RATE_LIMIT_IDLE_TTL,
                inquiry_max_ips,
            ),
        );
        // Per-IP throttle for the anonymous listing view beacon. Separate set
        // from the inquiry limiter (different, higher quota) but same bounded
        // construction so a rotating-IP flood can't grow the map without bound.
        let view_rpm = std::env::var("VIEW_RATE_LIMIT_RPM")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(VIEW_RATE_LIMIT_RPM);
        let view_rate_limiters = Arc::new(
            api_core::middleware::TenantRateLimiterSet::with_default_bounded(
                view_rpm,
                INQUIRY_RATE_LIMIT_IDLE_TTL,
                inquiry_max_ips,
            ),
        );
        // Per-IP throttle for the unauthenticated portal login endpoint. Same
        // bounded construction and client-IP keying as the inquiry/view sets,
        // but a separate, deliberately low quota so it acts as a brute-force /
        // credential-stuffing throttle without affecting other anonymous traffic.
        let login_rpm = std::env::var("LOGIN_RATE_LIMIT_RPM")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(LOGIN_RATE_LIMIT_RPM);
        let login_rate_limiters = Arc::new(
            api_core::middleware::TenantRateLimiterSet::with_default_bounded(
                login_rpm,
                INQUIRY_RATE_LIMIT_IDLE_TTL,
                inquiry_max_ips,
            ),
        );
        // Per-IP throttle for the unauthenticated price-map aggregation. Same
        // bounded construction and client-IP keying as the inquiry/view/login
        // sets, but a separate quota: each cache miss is a full-table double-CTE
        // aggregation, so distinct-key floods that bypass the result cache must
        // be throttled regardless of how cheap the sibling anonymous traffic is.
        let price_map_rpm = std::env::var("PRICE_MAP_RATE_LIMIT_RPM")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(PRICE_MAP_RATE_LIMIT_RPM);
        let price_map_rate_limiters = Arc::new(
            api_core::middleware::TenantRateLimiterSet::with_default_bounded(
                price_map_rpm,
                INQUIRY_RATE_LIMIT_IDLE_TTL,
                inquiry_max_ips,
            ),
        );
        // Per-IP throttle for the authenticated article-comment POST endpoint.
        // Same bounded construction and client-IP keying as the inquiry/view/
        // login/price-map sets, but a separate, deliberately low quota so one
        // authenticated account cannot flood an article with comments without
        // affecting the sibling anonymous traffic.
        let comment_rpm = std::env::var("COMMENT_RATE_LIMIT_RPM")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(COMMENT_RATE_LIMIT_RPM);
        let comment_rate_limiters = Arc::new(
            api_core::middleware::TenantRateLimiterSet::with_default_bounded(
                comment_rpm,
                INQUIRY_RATE_LIMIT_IDLE_TTL,
                inquiry_max_ips,
            ),
        );
        // Trusted reverse-proxy hop count for spoof-resistant client-IP
        // derivation (default 1 = a single reverse proxy in front of us).
        let inquiry_trusted_proxy_hops = std::env::var("INQUIRY_TRUSTED_PROXY_HOPS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(1);

        Ok(Self {
            db,
            portal_repo,
            reality_portal_repo,
            inquiries_handler,
            portal_password_reset_repo,
            password_reset_mailer,
            config,
            sso_sessions: Arc::new(Mutex::new(HashMap::new())),
            user_service,
            session_service,
            sso_token_service: SsoTokenService::new(),
            pm_api_client,
            pm_oauth_client,
            health_cache,
            token_cache,
            // Phase 1: shared host-resolution cache
            tenant_resolution_cache,
            // Phase 5.5: shared per-tenant rate limiter set (defense leak #15)
            tenant_rate_limiters,
            // Per-IP throttle for unauthenticated inquiry POSTs.
            inquiry_rate_limiters,
            // Per-IP throttle for the unauthenticated listing view beacon.
            view_rate_limiters,
            // Per-IP throttle for the unauthenticated portal login endpoint.
            login_rate_limiters,
            // Per-IP throttle for the unauthenticated price-map aggregation.
            price_map_rate_limiters,
            // Per-IP throttle for the authenticated article-comment POST.
            comment_rate_limiters,
            inquiry_trusted_proxy_hops,
        })
    }

    /// Acquire a connection for public (non-tenant-scoped) queries such as
    /// listing search/detail and inquiry create.
    ///
    /// On success, any stale RLS context from a previous request has been
    /// cleared so the caller sees a fresh session. If clearing fails we do
    /// NOT hand the connection back to the caller: we close it (to force
    /// the pool to open a fresh one later) and surface the error, because
    /// a silently-stale RLS context would be a tenant-isolation bypass.
    ///
    /// Callers must use the returned connection (`&mut *conn`) as the
    /// executor instead of passing `&self.db` directly — the latter is
    /// flagged by `scripts/check-rls-enforcement.sh` as an RLS violation.
    pub async fn acquire_public_conn(
        &self,
    ) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, sqlx::Error> {
        let mut conn = self.db.acquire().await?;
        if let Err(e) = db::clear_request_context(&mut *conn).await {
            tracing::warn!(
                error = %e,
                "Failed to clear stale RLS context on public connection acquire; dropping connection"
            );
            // Drop the connection explicitly. It returns to the pool and is
            // closed via the `after_release` hook configured on the pool
            // (see db::create_rls_safe_pool).
            drop(conn);
            return Err(e);
        }
        Ok(conn)
    }
}

// Phase 1 / Phase 2.5 (N1): Implement TenantMembershipProvider so the
// host-resolution extractors (`HostRlsConnection`) AND the unified
// `RequestPrincipal` extractor can obtain the db pool from this state.
//
// `RequestPrincipal` uses the pool to:
//   * load `users.principal_kind` per request (re-derived, never trusted
//     from the JWT — defense for leaks #8/#11),
//   * call `MembershipRepository::is_active(user, host_org)` when the
//     resolved host pins a real organization.
//
// `HostRlsConnection` itself performs no membership query — its tenant
// comes from host resolution, not from a login.
impl api_core::TenantMembershipProvider for AppState {
    fn db_pool(&self) -> &DbPool {
        &self.db
    }
}

// Make OAuthTokens cloneable
impl Clone for OAuthTokens {
    fn clone(&self) -> Self {
        Self {
            access_token: self.access_token.clone(),
            refresh_token: self.refresh_token.clone(),
            token_type: self.token_type.clone(),
            expires_in: self.expires_in,
        }
    }
}

// ==================== Mobile SSO token store tests (issue #820) ====================

#[cfg(test)]
mod sso_token_service_tests {
    use super::SsoTokenService;
    use crate::routes::sso::SsoUserInfo;

    fn user(id: &str) -> SsoUserInfo {
        SsoUserInfo {
            user_id: id.to_string(),
            email: format!("{id}@example.com"),
            name: format!("User {id}"),
            avatar_url: None,
        }
    }

    /// A freshly minted token validates exactly once, then is gone.
    #[tokio::test]
    async fn mobile_token_is_one_time_use() {
        let svc = SsoTokenService::new();
        let token = svc
            .create_mobile_token(&user("u1"), chrono::Duration::minutes(5))
            .await
            .expect("mint");

        let first = svc.validate_and_consume_token(&token).await;
        assert!(first.is_ok(), "first redemption should succeed");
        assert_eq!(first.unwrap().user_id, "u1");

        let second = svc.validate_and_consume_token(&token).await;
        assert!(
            second.is_err(),
            "second redemption of the same token must be rejected"
        );
    }

    /// An expired token is rejected on redemption (short-TTL enforcement).
    #[tokio::test]
    async fn mobile_token_expired_is_rejected() {
        let svc = SsoTokenService::new();
        // Mint already-expired (negative duration).
        let token = svc
            .create_mobile_token(&user("u2"), chrono::Duration::seconds(-1))
            .await
            .expect("mint");

        let result = svc.validate_and_consume_token(&token).await;
        assert!(result.is_err(), "expired token must be rejected");
    }

    /// Regression (issue #820): minting new tokens must sweep expired,
    /// never-redeemed tokens so the in-memory map cannot grow unboundedly.
    #[tokio::test]
    async fn mobile_token_mint_evicts_expired_entries() {
        let svc = SsoTokenService::new();

        // Insert 5 already-expired tokens that are never redeemed.
        for i in 0..5 {
            svc.create_mobile_token(&user(&format!("old{i}")), chrono::Duration::seconds(-1))
                .await
                .expect("mint expired");
        }
        // Each subsequent mint runs the sweep first, so after a single live
        // mint the only surviving entry is the live one — the 5 expired,
        // abandoned tokens are evicted rather than leaked.
        svc.create_mobile_token(&user("live"), chrono::Duration::minutes(5))
            .await
            .expect("mint live");

        assert_eq!(
            svc.len().await,
            1,
            "expired, never-redeemed tokens must be swept on mint"
        );
    }

    /// Regression (issue #820, PR #921): the eviction sweep on mint must only
    /// remove *expired* tokens — a still-live token minted earlier must survive
    /// later mints and remain redeemable. Guards against a `retain` predicate
    /// that is too aggressive (e.g. comparing against the new token's
    /// `expires_at` instead of `now`, or an inverted comparison), which the
    /// `mobile_token_mint_evicts_expired_entries` test alone cannot catch
    /// because it never holds more than one live token at assertion time.
    #[tokio::test]
    async fn mobile_token_mint_preserves_still_live_tokens() {
        let svc = SsoTokenService::new();

        // Mint a still-live token first.
        let live_first = svc
            .create_mobile_token(&user("first"), chrono::Duration::minutes(5))
            .await
            .expect("mint first live");

        // Interleave an already-expired token (to be swept) and a second live
        // token, then mint a third live token whose sweep must keep all live
        // entries intact.
        svc.create_mobile_token(&user("expired"), chrono::Duration::seconds(-1))
            .await
            .expect("mint expired");
        let live_second = svc
            .create_mobile_token(&user("second"), chrono::Duration::minutes(5))
            .await
            .expect("mint second live");
        svc.create_mobile_token(&user("third"), chrono::Duration::minutes(5))
            .await
            .expect("mint third live");

        // Only the single expired entry should have been swept; the three live
        // tokens must remain.
        assert_eq!(
            svc.len().await,
            3,
            "sweep on mint must preserve every still-live token"
        );

        // The earliest still-live token must remain redeemable (proves it was
        // not collaterally evicted by a later mint's sweep).
        let redeemed = svc.validate_and_consume_token(&live_first).await;
        assert!(
            redeemed.is_ok(),
            "a still-live token minted before later mints must remain redeemable"
        );
        assert_eq!(redeemed.unwrap().user_id, "first");

        // And the second live token is likewise intact and one-time-usable.
        let redeemed_second = svc.validate_and_consume_token(&live_second).await;
        assert!(
            redeemed_second.is_ok(),
            "all still-live tokens must survive the eviction sweep"
        );
        assert_eq!(redeemed_second.unwrap().user_id, "second");
    }
}

// ============ Token-cache exp-clamp tests (pm-security) ============
//
// Regression guard for code-review finding
// `code-review-reality-server-sso-token-cache-ignores-exp`: the SSO token
// validation cache stored every introspection result with a fixed TTL derived
// only from `ttl_seconds`, ignoring the PM token's own RFC 7662 `exp`. A token
// revoked/expired upstream was therefore still served as `active` from the cache
// for up to the full TTL — a stale-auth acceptance window. `set` now clamps each
// entry's lifetime to `min(ttl, token_exp - now)` so a cache hit can never
// outlive the token.
#[cfg(test)]
mod token_validation_cache_exp_tests {
    use super::TokenValidationCache;
    use std::time::Duration;

    /// A cached entry must never be served past the token's own `exp`. The cache
    /// TTL here is a long hour but the token expires in ~1 s, so only the `exp`
    /// clamp can expire the entry. A sibling entry stored WITHOUT an `exp` is
    /// still served after the same wait, proving the clamp — not merely the
    /// sleep — is what expires the first entry.
    ///
    /// Fails before the fix: `set` ignored `exp` (fixed TTL), so the `exp`-bound
    /// entry would still be served after the sleep and the `is_none()` assertion
    /// below would fail.
    #[tokio::test]
    async fn entry_is_not_served_past_token_exp() {
        // Long cache TTL so only the token `exp` can expire the clamped entry.
        let cache = TokenValidationCache::new(3600, 100);

        let exp_soon = "tok-exp-soon";
        let no_exp = "tok-no-exp";

        // Token expires ~1 second from now.
        let token_exp = chrono::Utc::now().timestamp() + 1;
        cache
            .set(
                exp_soon,
                true,
                Some("u-1".to_string()),
                None,
                Some(token_exp),
            )
            .await;
        // No token `exp` — the default (long) TTL applies unchanged.
        cache
            .set(no_exp, true, Some("u-2".to_string()), None, None)
            .await;

        // Both are live immediately after being cached.
        assert!(
            cache.get(exp_soon).await.is_some(),
            "a freshly cached entry must be served before the token expires",
        );
        assert!(cache.get(no_exp).await.is_some());

        // Wait until we are safely past the token's `exp` (tokio sleep never
        // returns early, so elapsed time is always >= the token lifetime).
        tokio::time::sleep(Duration::from_millis(1500)).await;

        assert!(
            cache.get(exp_soon).await.is_none(),
            "an entry whose token `exp` has passed must NOT be served from the \
             cache, even though the cache TTL (3600s) has not elapsed",
        );
        // The clamp is the cause: the exp-less entry is still served on the long
        // TTL, so the sleep alone did not expire everything.
        assert!(
            cache.get(no_exp).await.is_some(),
            "an entry with no token `exp` must still be served on the default TTL",
        );
    }
}

// Regression (code-review finding: reality-server token cache evicts an
// arbitrary entry). When `TokenValidationCache::set` hits the capacity bound
// and no expired entries can be reaped, it must evict the entries CLOSEST to
// expiry — not whichever entries `HashMap` iteration happens to yield first.
// The old `cache.iter().take(n)` fallback picked victims in non-deterministic
// hash order, so a token still valid for almost the full TTL could be dropped
// while a near-dead one survived. `set` now sorts candidates by `expires_at`
// and evicts the soonest-to-expire first.
#[cfg(test)]
mod token_validation_cache_eviction_tests {
    use super::TokenValidationCache;

    /// The longest-lived entry must survive a capacity eviction; the
    /// soonest-to-expire live entry must be the one dropped.
    ///
    /// The scenario is repeated many times with a fresh cache each iteration.
    /// `HashMap`'s iteration order is randomized per instance (SipHash with a
    /// per-map seed), so the pre-fix `iter().take(1)` fallback evicted a
    /// uniformly random victim: across this many independent rounds it would,
    /// with overwhelming probability, drop the long-lived entry at least once
    /// and fail the assertion. The fix evicts deterministically by `expires_at`,
    /// so the long-lived entry survives every round.
    #[tokio::test]
    async fn capacity_eviction_drops_soonest_to_expire_not_arbitrary() {
        // 50 independent rounds: pre-fix, P(long-lived survives all) = 2^-50.
        for round in 0..50 {
            // Capacity 2, long TTL so only the `exp` clamp sets entry lifetimes.
            let cache = TokenValidationCache::new(3600, 2);
            let now = chrono::Utc::now().timestamp();

            // "long" is valid for ~an hour; "short" expires in ~5s (still live
            // at eviction time, but soonest-to-expire of the two).
            cache
                .set(
                    "tok-long",
                    true,
                    Some("u-long".to_string()),
                    None,
                    Some(now + 3600),
                )
                .await;
            cache
                .set(
                    "tok-short",
                    true,
                    Some("u-short".to_string()),
                    None,
                    Some(now + 5),
                )
                .await;

            // Cache is now at capacity (2 == max). Inserting a third entry
            // triggers the capacity eviction: no entry is expired yet, so the
            // soonest-to-expire live entry ("tok-short") must be evicted.
            cache
                .set(
                    "tok-new",
                    true,
                    Some("u-new".to_string()),
                    None,
                    Some(now + 3600),
                )
                .await;

            assert!(
                cache.get("tok-long").await.is_some(),
                "round {round}: the long-lived entry must survive capacity eviction, \
                 not be dropped in arbitrary hash order",
            );
            assert!(
                cache.get("tok-short").await.is_none(),
                "round {round}: the soonest-to-expire entry must be the one evicted",
            );
            assert!(
                cache.get("tok-new").await.is_some(),
                "round {round}: the just-inserted entry must be present",
            );
        }
    }

    /// Capacity eviction must also be counted in the eviction metric, so the
    /// `/health` cache dashboard reflects pressure-driven drops and not only the
    /// expired-entry sweep.
    #[tokio::test]
    async fn capacity_eviction_is_counted_in_metrics() {
        let cache = TokenValidationCache::new(3600, 2);
        let now = chrono::Utc::now().timestamp();

        cache.set("a", true, None, None, Some(now + 3600)).await;
        cache.set("b", true, None, None, Some(now + 10)).await;
        // Third insert forces one capacity eviction (no expired entries).
        cache.set("c", true, None, None, Some(now + 3600)).await;

        let metrics = cache.get_metrics().await;
        assert!(
            metrics.evictions >= 1,
            "a capacity-driven eviction must increment the evictions metric",
        );
    }
}

#[cfg(test)]
mod pm_oauth_client_timeout_tests {
    use super::{
        build_pm_oauth_client, build_pm_oauth_client_with, PM_OAUTH_CONNECT_TIMEOUT,
        PM_OAUTH_REQUEST_TIMEOUT,
    };
    use std::time::{Duration, Instant};

    /// The default-configured SSO client must build successfully and the
    /// documented defaults must be bounded and non-zero. A build failure used to
    /// degrade silently to the timeout-less `reqwest::Client::default()` via
    /// `.unwrap_or_default()`; `build_pm_oauth_client` now returns a `Result`
    /// that is propagated to startup instead of panicking, and this guards that
    /// the happy path still produces a client.
    #[test]
    fn default_sso_client_builds_with_bounded_timeouts() {
        assert!(
            build_pm_oauth_client().is_ok(),
            "the default SSO client must build on a healthy environment",
        );
        assert!(
            PM_OAUTH_REQUEST_TIMEOUT > Duration::ZERO,
            "request timeout must be a positive bound",
        );
        assert!(
            PM_OAUTH_CONNECT_TIMEOUT > Duration::ZERO,
            "connect timeout must be a positive bound",
        );
        assert!(
            PM_OAUTH_CONNECT_TIMEOUT <= PM_OAUTH_REQUEST_TIMEOUT,
            "connect bound should not exceed the overall request bound",
        );
    }

    /// A PM endpoint that accepts the TCP connection but never answers must NOT
    /// hang the SSO call forever: the request timeout has to fire and surface as
    /// an error. Proves the client the SSO handlers share actually enforces a
    /// bounded request timeout — the whole reason this client exists.
    #[tokio::test]
    async fn stalled_pm_endpoint_hits_request_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("addr");
        // Accept connections and hold them open without ever writing a response,
        // so only a client-side timeout can end the request.
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((sock, _)) = listener.accept().await {
                held.push(sock); // keep the socket alive; never reply
            }
        });

        let timeout = Duration::from_millis(300);
        let client = build_pm_oauth_client_with(timeout, timeout)
            .expect("the SSO client must build on a healthy environment");
        let start = Instant::now();
        let result = client.get(format!("http://{addr}/")).send().await;
        let elapsed = start.elapsed();

        let err = result.expect_err("a stalled PM endpoint must surface as an error, not hang");
        assert!(err.is_timeout(), "the error must be a timeout, got: {err}");
        assert!(
            elapsed < Duration::from_secs(5),
            "the request must abort near the 300ms bound, not hang (took {elapsed:?})",
        );
    }
}

#[cfg(test)]
mod pm_api_client_build_tests {
    use super::PmApiClient;

    /// Regression (code-review: reality-server PM API client build `.expect`):
    /// `PmApiClient::new` used to `.expect("Failed to create HTTP client")`,
    /// which panics the process on a builder failure (e.g. TLS backend init).
    /// It now returns a `Result` so the error is propagated to startup and
    /// surfaced cleanly instead of unwinding. This test pins that contract: the
    /// constructor returns a fallible `Result` and yields `Ok` on a healthy
    /// environment. The assertion only compiles while `new` returns `Result`,
    /// so a revert to a panicking constructor breaks the build here.
    #[test]
    fn new_returns_result_and_builds_on_healthy_env() {
        let client = PmApiClient::new("http://127.0.0.1:9/readiness".to_string(), 5);
        assert!(
            client.is_ok(),
            "PmApiClient::new must return Ok on a healthy environment, not panic",
        );
    }
}

// ================ PM-API client retry tests (pm-integration) =================
//
// The `/readiness` probe is a side-effect-free GET, so the PM-API health client
// retries transient failures (transport error or a retryable 5xx/429) instead
// of pinning the 30 s health cache to "unhealthy" on a single blip. These tests
// pin the three invariants of that retry loop: it re-issues on a retryable
// status and recovers, it is BOUNDED (no infinite retry on a persistent
// outage), and it does NOT retry a definitive 4xx. Deterministic — driven by a
// request-counting stub, no timing assertions.
#[cfg(test)]
mod pm_api_client_retry_tests {
    use super::{PmApiClient, PM_API_HEALTH_MAX_ATTEMPTS};
    use axum::{extract::State, http::StatusCode, routing::get, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::Duration;

    /// Spin a throwaway readiness stub on 127.0.0.1 that counts every request
    /// and answers with a caller-decided (status, body) based on the current
    /// hit count. Returns `(readiness_url, hit_counter)`.
    async fn spawn_counting_stub<F>(responder: F) -> (String, Arc<AtomicUsize>)
    where
        F: Fn(usize) -> (StatusCode, String) + Clone + Send + Sync + 'static,
    {
        let counter = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/readiness",
                get({
                    let responder = responder.clone();
                    move |State(counter): State<Arc<AtomicUsize>>| {
                        let responder = responder.clone();
                        async move {
                            // 1-based attempt number for this request.
                            let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
                            responder(n)
                        }
                    }
                }),
            )
            .with_state(counter.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/readiness"), counter)
    }

    /// A retryable upstream status (503) on the first attempt followed by a 200
    /// must be retried and recover to a healthy verdict — the whole point of the
    /// retry loop. Also proves the probe actually re-issues the request.
    #[tokio::test]
    async fn retries_retryable_status_then_succeeds() {
        let (url, hits) = spawn_counting_stub(|n| {
            if n == 1 {
                (StatusCode::SERVICE_UNAVAILABLE, "pm warming up".to_string())
            } else {
                (
                    StatusCode::OK,
                    r#"{"status":"healthy","version":"1.2.3"}"#.to_string(),
                )
            }
        })
        .await;

        // 2 attempts, tiny backoff so the test stays fast.
        let client = PmApiClient::new_with_retry(url, 5, 2, Duration::from_millis(1))
            .expect("client must build on a healthy environment");
        let result = client.check_health().await;

        assert_eq!(
            result.status, "healthy",
            "a 503-then-200 sequence must recover to healthy via retry, got {result:?}",
        );
        assert_eq!(result.version.as_deref(), Some("1.2.3"));
        assert_eq!(
            hits.load(Ordering::SeqCst),
            2,
            "the probe must retry exactly once (2 total requests)",
        );
    }

    /// A persistent 503 must NOT retry forever: the probe stops after exactly
    /// `max_attempts` requests and returns the unhealthy verdict. This is the
    /// bound that keeps a PM outage from amplifying into a request storm.
    #[tokio::test]
    async fn gives_up_after_max_attempts_on_persistent_outage() {
        let (url, hits) =
            spawn_counting_stub(|_| (StatusCode::SERVICE_UNAVAILABLE, "pm down".to_string())).await;

        let client = PmApiClient::new_with_retry(url, 5, 3, Duration::from_millis(1))
            .expect("client must build on a healthy environment");
        let result = client.check_health().await;

        assert_eq!(
            result.status, "unhealthy",
            "a persistent outage must surface as unhealthy, got {result:?}",
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            3,
            "the probe must be bounded at max_attempts (3), not retry unbounded",
        );
    }

    /// A definitive 4xx (e.g. 404 — wrong readiness URL) is NOT a transient
    /// condition and must not be retried: a retry cannot change a client error.
    #[tokio::test]
    async fn does_not_retry_client_error() {
        let (url, hits) =
            spawn_counting_stub(|_| (StatusCode::NOT_FOUND, "no such route".to_string())).await;

        let client = PmApiClient::new_with_retry(url, 5, 3, Duration::from_millis(1))
            .expect("client must build on a healthy environment");
        let result = client.check_health().await;

        assert_eq!(result.status, "unhealthy");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "a 4xx must be returned on the first attempt, not retried",
        );
    }

    /// The default attempt budget must be bounded and allow at least one retry,
    /// and `new` must inherit it (not degrade to a no-retry client).
    #[test]
    fn default_attempt_budget_is_bounded_and_retries() {
        // Const-evaluated so a bad default breaks the build, not just the test run.
        const {
            assert!(
                PM_API_HEALTH_MAX_ATTEMPTS >= 2,
                "the default budget must permit at least one retry",
            );
            assert!(
                PM_API_HEALTH_MAX_ATTEMPTS <= 5,
                "the default budget must stay small so a genuine outage fails fast",
            );
        }
        assert!(
            PmApiClient::new("http://127.0.0.1:9/readiness".to_string(), 5).is_ok(),
            "the default client must build on a healthy environment",
        );
    }
}

#[cfg(test)]
mod portal_session_ttl_tests {
    use super::{portal_session_ttl, PORTAL_SESSION_TTL_DAYS, PORTAL_SESSION_TTL_SECONDS};

    /// Regression (code-review: reality-server session TTL duplicated): the
    /// 7-day portal session lifetime used to be hard-coded independently in six
    /// places — the session-row `expires_at` (`create_session`,
    /// `create_mobile_session`, `refresh_session`), the session JWT `exp`, the
    /// `/login` response `expires_at`, the `portal_session` cookie `Max-Age`,
    /// and the SSO `expires_in` fields. They were only *coincidentally* equal,
    /// so editing one could silently desync the rest. They now all derive from
    /// [`PORTAL_SESSION_TTL_DAYS`]. This test pins that the shared
    /// representations stay in lock-step and keep the original 7-day value.
    ///
    /// It references the consolidated API (`portal_session_ttl`,
    /// `PORTAL_SESSION_TTL_SECONDS`), so it does not compile against the
    /// pre-consolidation tree — the failing-before-fix proof for this dedup.
    #[test]
    fn all_representations_agree() {
        // Const-evaluated so a drifting derivation breaks the build, not just
        // the test run.
        const {
            assert!(
                PORTAL_SESSION_TTL_SECONDS == PORTAL_SESSION_TTL_DAYS * 24 * 60 * 60,
                "seconds constant must derive from the day constant",
            );
            assert!(
                PORTAL_SESSION_TTL_DAYS == 7,
                "portal session TTL must stay 7 days (behaviour unchanged)",
            );
            assert!(
                PORTAL_SESSION_TTL_SECONDS == 604_800,
                "7 days is 604_800 seconds",
            );
        }
        // The chrono Duration helper agrees with the seconds constant, so the
        // DB/JWT expiry path and the cookie/`expires_in` path can never drift.
        assert_eq!(
            portal_session_ttl().num_seconds(),
            PORTAL_SESSION_TTL_SECONDS,
            "chrono TTL must equal the seconds constant",
        );
    }
}

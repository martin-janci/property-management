//! PM OAuth provider client (PKCE, token exchange, userinfo, token introspection).
//!
//! The reality-server SSO flow is an OIDC *consumer* of the Property Management
//! OAuth provider, and this module is the whole PM-facing seam of that flow: the
//! PKCE verifier/challenge pair minted before the authorize redirect, the
//! authorization-code → token exchange, the userinfo fetch, and RFC 7662 token
//! introspection (with the Story 104.2 validation cache) — together with the
//! `OAuthTokens` / `TokenIntrospectionResponse` response shapes it deserializes
//! into. Collecting the PM-call layer in one module keeps the log-then-generic
//! error contract (the returned `anyhow::Error` wraps the VERBATIM PM response
//! body, which callers must never surface to the client — see `super::errors`)
//! and the negative-cache-poisoning / cache-invalidation invariants in one
//! place, away from the HTTP handlers that consume them.
//!
//! Split out of `sso/mod.rs` (and, for the PKCE helpers, out of `sso/web.rs`)
//! for navigability; the items used by the handlers in the sibling modules are
//! re-exported so call sites still reach them as
//! `routes::sso::{OAuthTokens, TokenIntrospectionResponse, ...}`, `web` reaches
//! the call helpers and the PKCE helpers via `super::pm_client`, and the DB-free
//! `introspect_pm_token_inner` core is reached by its tests as
//! `routes::sso::pm_client::introspect_pm_token_inner`. Behaviour is unchanged
//! — items moved verbatim.

use serde::Deserialize;

use super::SsoUserInfo;
use crate::state::AppState;

/// Token response from PM OAuth.
#[derive(Debug, Deserialize)]
pub struct OAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub expires_in: u64,
}

/// Token introspection response.
#[derive(Debug, Deserialize)]
pub struct TokenIntrospectionResponse {
    pub active: bool,
    pub sub: Option<String>,
    pub client_id: Option<String>,
    pub scope: Option<String>,
    /// Token expiry as an RFC 7662 NumericDate (seconds since the Unix epoch),
    /// when the PM introspection endpoint reports one. Used to bound the
    /// validation-cache entry's TTL so a cache hit can never outlive the token
    /// (code-review finding: SSO token cache ignores `exp`). Absent → the
    /// default cache TTL applies.
    pub exp: Option<i64>,
}

/// A non-2xx HTTP status returned by a PM identity-provider call, carried as a
/// typed `anyhow` error source so the SSO error classifier
/// ([`super::errors::pm_call_failed_unreachable`]) can distinguish a PM-side
/// *server* error (5xx — incl. 502/504; a transient outage, retryable, and NOT
/// a genuine token verdict) from a genuine client/upstream rejection (4xx — a
/// bad/expired token or auth code) WITHOUT string-parsing the error message.
///
/// The verbatim PM response body is NOT stored here — the callers attach it via
/// `.context(...)`, so it is still logged server-side only and never surfaced
/// to the unauthenticated caller (log-then-generic convention, see
/// `super::errors`). The `Display` here is deliberately status-only.
#[derive(Debug)]
pub(super) struct PmHttpStatusError(reqwest::StatusCode);

impl PmHttpStatusError {
    /// Whether the PM response was a 5xx (incl. 502/504) — a transient PM-side
    /// outage rather than a genuine token verdict, so the SSO handlers surface
    /// it as a retryable `503` instead of conflating it with an invalid token.
    pub(super) fn is_server_error(&self) -> bool {
        self.0.is_server_error()
    }
}

impl std::fmt::Display for PmHttpStatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PM responded with HTTP {}", self.0)
    }
}

impl std::error::Error for PmHttpStatusError {}

/// Parse a PM OAuth JSON response, or turn a non-2xx status into an error that
/// carries the response body.
///
/// Shared by [`exchange_code_for_tokens`] and [`get_user_info`] so the
/// "if not success, read the body into the error; else deserialize the JSON"
/// shape lives in exactly one place. The returned error wraps the verbatim PM
/// response body, so callers keep logging it server-side only and never surface
/// it to the client (log-then-generic convention, see `super::errors`).
///
/// A non-2xx status is tagged with a [`PmHttpStatusError`] source so the SSO
/// classifier can treat a PM 5xx (outage) as a retryable `503` rather than a
/// genuine rejection — see [`super::errors::pm_call_failed_unreachable`].
async fn parse_pm_json_response<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
    failure_context: &str,
) -> Result<T, anyhow::Error> {
    let status = response.status();
    if !status.is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(anyhow::Error::new(PmHttpStatusError(status))
            .context(format!("{failure_context} (HTTP {status}): {error_text}")));
    }

    Ok(response.json().await?)
}

/// Exchange authorization code for tokens.
pub(super) async fn exchange_code_for_tokens(
    state: &AppState,
    code: &str,
    code_verifier: &str,
) -> Result<OAuthTokens, anyhow::Error> {
    let response = state
        .pm_oauth_client
        .post(&state.config.pm_oauth_token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &state.config.sso_callback_url),
            ("client_id", &state.config.pm_client_id),
            ("client_secret", &state.config.pm_client_secret),
            ("code_verifier", code_verifier),
        ])
        .send()
        .await?;

    parse_pm_json_response(response, "Token exchange failed").await
}

/// Get user info from PM OAuth server.
pub(super) async fn get_user_info(
    state: &AppState,
    access_token: &str,
) -> Result<SsoUserInfo, anyhow::Error> {
    let response = state
        .pm_oauth_client
        .get(&state.config.pm_userinfo_url)
        .bearer_auth(access_token)
        .send()
        .await?;

    parse_pm_json_response(response, "Failed to get user info").await
}

/// Introspect PM token with caching (Epic 104.2).
///
/// Uses cached validation result if available and not expired (60 second TTL).
/// This reduces load on the PM API and improves response times for repeated
/// token validations.
pub(super) async fn introspect_pm_token(
    state: &AppState,
    token: &str,
) -> Result<TokenIntrospectionResponse, anyhow::Error> {
    introspect_pm_token_inner(
        &state.token_cache,
        &state.pm_oauth_client,
        &state.config.pm_introspect_url,
        &state.config.pm_client_id,
        &state.config.pm_client_secret,
        token,
        false,
    )
    .await
}

/// Introspect PM token, first EVICTING any cached validation for `token` so the
/// result reflects the authoritative live PM state (Epic 104.2 cache
/// invalidation).
///
/// SECURITY (code-review finding
/// `code-review-reality-server-sso-token-cache-no-invalidate`): the token
/// validation cache short-circuits introspection for up to its 60 s TTL. On a
/// revocation-propagation path — `sync_session`, whose entire job is to carry a
/// PM-side logout / token revocation through to the portal session — a stale
/// *positive* cache entry (`active=true` written before the token was revoked)
/// would hide the revocation for the rest of the TTL, so the sync would read
/// `active=true`, skip invalidation, and leave the portal session usable after
/// PM sign-out. Evicting the entry first forces a live introspection, so
/// revocation is observed immediately instead of up to a minute late. The cache
/// is then re-populated with the fresh verdict via the normal success path.
pub(super) async fn introspect_pm_token_fresh(
    state: &AppState,
    token: &str,
) -> Result<TokenIntrospectionResponse, anyhow::Error> {
    introspect_pm_token_inner(
        &state.token_cache,
        &state.pm_oauth_client,
        &state.config.pm_introspect_url,
        &state.config.pm_client_id,
        &state.config.pm_client_secret,
        token,
        true,
    )
    .await
}

/// DB-free core of [`introspect_pm_token`], taking only the token cache and the
/// PM introspection endpoint config so the negative-cache-poisoning invariant
/// is unit-testable without an `AppState`/database.
///
/// Negative-cache poisoning guard: an introspection *failure* — a PM 5xx
/// outage, a 502/504 gateway error, or a transport error — tells us nothing
/// about the token's real state. RFC 7662 reports a genuinely inactive token as
/// an HTTP 2xx carrying `{"active": false}`, so a real "inactive" verdict is
/// always recorded via the success path below. We therefore cache ONLY
/// successful responses; a non-2xx status returns an error WITHOUT writing the
/// cache, so a transient PM outage cannot deny every session presenting that
/// token for the full cache TTL (Epic 104.2).
pub(super) async fn introspect_pm_token_inner(
    token_cache: &crate::state::TokenValidationCache,
    client: &reqwest::Client,
    introspect_url: &str,
    client_id: &str,
    client_secret: &str,
    token: &str,
    force_refresh: bool,
) -> Result<TokenIntrospectionResponse, anyhow::Error> {
    // Cache invalidation (code-review finding
    // `code-review-reality-server-sso-token-cache-no-invalidate`): callers on a
    // revocation-propagation path pass `force_refresh` to evict any stale entry
    // for this token BEFORE the cache read below, so a positive verdict cached
    // before the token was revoked can never short-circuit a live re-check. A
    // non-2xx introspection still returns an error without re-caching (the
    // negative-cache-poisoning guard below), so eviction on this path is
    // fail-safe: it can only drop a stale entry, never install a bad one.
    if force_refresh {
        token_cache.invalidate(token).await;
    }

    // Story 104.2: Check cache first
    if let Some(cached) = token_cache.get(token).await {
        tracing::debug!(active = cached.active, "SSO token validation cache hit");
        return Ok(TokenIntrospectionResponse {
            active: cached.active,
            sub: cached.sub,
            client_id: None,
            scope: cached.scope,
            // The cache entry's own TTL is already bounded by the token `exp`
            // (see `TokenValidationCache::set`); the `exp` is not re-surfaced on
            // a hit because nothing downstream consumes it beyond that clamp.
            exp: None,
        });
    }

    // Cache miss - perform actual introspection
    tracing::debug!("SSO token validation cache miss, calling PM API");
    let response = client
        .post(introspect_url)
        .form(&[
            ("token", token),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ])
        .send()
        .await?;

    let status = response.status();
    if !status.is_success() {
        let error_text = response.text().await.unwrap_or_default();
        // Do NOT cache: a non-2xx introspection response (PM 5xx/outage,
        // gateway error, auth misconfig) is not a genuine `active=false`
        // verdict. Caching it as inactive would poison the negative cache and
        // deny otherwise-valid sessions for the full TTL during a transient PM
        // introspection outage.
        //
        // Tag the status as a typed `PmHttpStatusError` source so the SSO
        // handlers can tell a PM 5xx *outage* (retryable `503`) from a genuine
        // rejection, instead of collapsing the outage into an invalid-token
        // `4xx` (finding `code-review-reality-server-sso-outage-401-conflation`).
        return Err(
            anyhow::Error::new(PmHttpStatusError(status)).context(format!(
                "Token introspection failed (HTTP {status}): {error_text}"
            )),
        );
    }

    let result: TokenIntrospectionResponse = response.json().await?;

    // Story 104.2: Cache the definitive validation result — including a genuine
    // `active=false`, which arrives here as an HTTP 2xx per RFC 7662.
    token_cache
        .set(
            token,
            result.active,
            result.sub.clone(),
            result.scope.clone(),
            // Bound the cache entry by the token's own expiry so a revoked or
            // expired token is never served past its `exp` (code-review finding:
            // SSO token cache ignores `exp`).
            result.exp,
        )
        .await;

    tracing::debug!(active = result.active, "SSO token validated and cached");

    Ok(result)
}

// ==================== PKCE Helpers ====================

/// Generate PKCE code verifier (43-128 chars).
///
/// Uses OS CSPRNG directly — the verifier is the proof-of-possession secret
/// that makes PKCE effective against authorization-code interception attacks,
/// so it must be unpredictable even under adversarial timing.
///
/// Returns `Err` if the OS entropy source is unavailable rather than panicking
/// the worker — the caller surfaces this as a `503 Service Unavailable`.
pub(super) fn generate_code_verifier() -> Result<String, String> {
    use rand::TryRng;
    let mut bytes = [0u8; 32];
    rand::rngs::SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|e| format!("OS RNG unavailable: {e}"))?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        bytes,
    ))
}

/// Generate PKCE code challenge from verifier.
pub(super) fn generate_code_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(verifier.as_bytes());
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, hash)
}

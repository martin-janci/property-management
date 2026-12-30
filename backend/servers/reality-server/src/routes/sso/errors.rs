//! SSO callback step-failure → sanitized client-response mapping.
//!
//! The SSO callback and the sibling JSON handlers (mobile token exchange /
//! validation, session sync) share one failure policy: log the full underlying
//! error server-side and return only a fixed, generic message under a stable
//! machine-readable `code`, never leaking persistence detail (sqlx/Postgres
//! schema names, driver state) or the verbatim PM OAuth/userinfo provider body
//! to an unauthenticated caller. The helpers below encode that policy —
//! [`sso_callback_sanitized_error`] (the shared base), its `500`
//! persistence-step specialization [`sso_callback_internal_error`], the
//! transport-outage classifier [`pm_call_failed_unreachable`], and the PM-call
//! mapper [`sso_callback_pm_call_error`] that turns an outage into a retryable
//! `503` and any other failure into the step-specific `400`.
//!
//! Split out of `sso/mod.rs` for navigability; the items below are re-exported
//! from the parent module so call sites and tests still reach them as
//! `routes::sso::{sso_callback_sanitized_error, sso_callback_internal_error,
//! pm_call_failed_unreachable, sso_callback_pm_call_error}`. Behaviour is
//! unchanged — items moved verbatim.

use axum::{http::StatusCode, Json};

use super::SsoError;

/// Map a failed SSO-callback step into a sanitized client response: log the
/// full underlying error server-side and return only the fixed, generic
/// `client_message` to the caller under the stable machine-readable `code`.
///
/// SECURITY: the underlying error (`e`) from these steps routinely carries
/// detail that must never reach an unauthenticated SSO caller — sqlx/Postgres
/// schema information (table, column and constraint names, driver messages)
/// from the persistence steps, and the verbatim upstream/provider response body
/// from the PM OAuth token-exchange and userinfo calls (see
/// `exchange_code_for_tokens` / `get_user_info`, which wrap the raw provider
/// text). We log it server-side (so operators can still diagnose the failure)
/// and return only the generic `client_message` in the body. Mirrors the
/// log-then-generic convention used elsewhere in the reality-server routes
/// (e.g. `users.rs`, `inactive_pm_token_response`).
///
/// `status` is the HTTP status for the client (upstream failures stay a `400`;
/// persistence failures are a `500` via [`sso_callback_internal_error`]).
pub(super) fn sso_callback_sanitized_error(
    status: StatusCode,
    code: &'static str,
    client_message: &'static str,
    e: &dyn std::fmt::Display,
) -> (StatusCode, Json<SsoError>) {
    tracing::error!(error = %e, code, status = %status, "SSO callback step failed");
    (status, Json(SsoError::new(code, client_message)))
}

/// `500` specialization of [`sso_callback_sanitized_error`] for SSO
/// persistence-step failures (user upsert, session creation). Used by every
/// SSO JSON handler that persists via a DB-backed service — the OAuth callback
/// as well as the mobile token exchange / validation and session-sync handlers
/// — so a raw `sqlx`/`anyhow` DB error (table, column and constraint names,
/// sometimes pool/TLS state) is logged server-side but never interpolated into
/// the client-facing `SsoError` body.
pub(super) fn sso_callback_internal_error(
    code: &'static str,
    client_message: &'static str,
    e: &dyn std::fmt::Display,
) -> (StatusCode, Json<SsoError>) {
    sso_callback_sanitized_error(StatusCode::INTERNAL_SERVER_ERROR, code, client_message, e)
}

/// Map a rejected SSO `redirect_uri` (the `Err` reason from
/// `check_redirect_uri_allowed`, surfaced by the `/api/v1/sso/login` handler)
/// into a sanitized `400` client response under the stable `invalid_redirect_uri`
/// code.
///
/// SECURITY: the rejection `reason` must never reach the unauthenticated caller
/// — it carries the attacker-reflected redirect input (the raw scheme/origin),
/// the underlying `url`-crate parse error (`invalid URL: <ParseError>`), and
/// discloses that an allowlist governs post-SSO redirects. We log the full
/// reason server-side (so operators can diagnose a misconfigured allowlist) and
/// return only a fixed, generic message in the body — the same log-then-generic
/// policy the callback / mobile / sync handlers use via
/// [`sso_callback_sanitized_error`]. A rejected redirect is a client error, so
/// it logs at `warn!` (not `error!`) and is not a server fault.
pub(super) fn invalid_redirect_uri_response(
    reason: &dyn std::fmt::Display,
) -> (StatusCode, Json<SsoError>) {
    tracing::warn!(reason = %reason, code = "invalid_redirect_uri", "SSO login rejected redirect_uri");
    (
        StatusCode::BAD_REQUEST,
        Json(SsoError::new(
            "invalid_redirect_uri",
            "The requested redirect target is not permitted.",
        )),
    )
}

/// Map an OAuth error the PM identity provider returns on the callback redirect
/// (`/api/v1/sso/callback?error=...&error_description=...`) into a sanitized
/// `400` client response under the stable `sso_authorization_failed` code.
///
/// SECURITY: both `error` and `error_description` arrive as query parameters on
/// the callback URL the browser follows, so they are entirely upstream-/
/// attacker-controlled free text. Reflecting them verbatim into the client body
/// (the previous behaviour) leaked provider-internal detail — the PM
/// `error_description` can carry issuer/endpoint/client-config hints — and
/// turned the unauthenticated callback into a reflected-content vector (an
/// attacker can craft a callback link with any `error_description`). We log the
/// raw upstream pair server-side so operators can still diagnose the provider
/// rejection, and return only a fixed, generic message to the caller — the same
/// log-then-generic policy the rest of the callback uses via
/// [`sso_callback_sanitized_error`]. An upstream rejection is a client/upstream
/// fault, not a server fault, so it logs at `warn!` (not `error!`).
pub(super) fn sso_callback_upstream_oauth_error(
    error: &str,
    error_description: Option<&str>,
) -> (StatusCode, Json<SsoError>) {
    tracing::warn!(
        upstream_error = %error,
        upstream_error_description = error_description.unwrap_or(""),
        code = "sso_authorization_failed",
        "SSO callback: PM identity provider returned an OAuth error"
    );
    (
        StatusCode::BAD_REQUEST,
        Json(SsoError::new(
            "sso_authorization_failed",
            "Sign-in with the identity provider failed. Please try again.",
        )),
    )
}

/// Classify whether a PM OAuth/SSO call failure is a *transient PM outage* —
/// the TCP connect was refused, DNS/TLS failed, the connect-/request-timeout
/// fired, OR PM answered with a 5xx (incl. 502/504) — as opposed to PM actively
/// *rejecting* the request with a genuine `4xx` verdict (bad/expired token or
/// auth code).
///
/// A transient outage is a service-availability problem (PM is down, unreachable
/// or erroring), so the SSO handlers surface it as a retryable
/// `503 Service Unavailable`. A genuine upstream `4xx` rejection is the caller's
/// problem and stays a `400`. Without this split a PM outage looked like a
/// client error — telling the caller the request itself was malformed and not to
/// retry, and (for a mobile client introspecting a *valid* token) potentially
/// forcing a spurious re-login — i.e. the graceful-fail silently mis-degraded
/// (task pm-integration-pm-api-client-timeout; finding
/// `code-review-reality-server-sso-outage-401-conflation`).
///
/// The PM-call helpers return `anyhow::Error` that carries the distinction as a
/// typed source: a transport failure carries a `reqwest::Error` (connect/timeout),
/// and a non-2xx *response* carries a [`PmHttpStatusError`] with the HTTP status.
/// A PM 5xx response and a transport failure are both treated as a transient
/// outage; only a genuine `4xx` response (whose `PmHttpStatusError` is not a
/// server error) stays a client-side `400`.
///
/// [`PmHttpStatusError`]: super::pm_client::PmHttpStatusError
pub(super) fn pm_call_failed_unreachable(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        // Transport failure: connect refused / DNS / TLS / connect-or-request timeout.
        if cause
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|e| e.is_timeout() || e.is_connect())
        {
            return true;
        }
        // PM answered, but with a 5xx (incl. 502/504): a transient PM-side
        // outage, not a genuine token verdict — retryable, just like a
        // transport failure. A 4xx response stays a client-side rejection.
        cause
            .downcast_ref::<super::pm_client::PmHttpStatusError>()
            .is_some_and(|e| e.is_server_error())
    })
}

/// Map a failed PM identity-provider call in the SSO callback — the OAuth
/// token exchange (`exchange_code_for_tokens`) or the userinfo fetch
/// (`get_user_info`) — to a sanitized client response.
///
/// Both callback PM calls share one policy: a transport *outage* (see
/// [`pm_call_failed_unreachable`]) is a retryable `503`
/// `identity_provider_unavailable`, while any other failure (a genuine upstream
/// rejection — bad/expired auth code) is the caller's problem and stays a `400`
/// under the step-specific `fallback_code` / `fallback_message`. Either way the
/// underlying error is logged server-side and never interpolated into the
/// client body (via [`sso_callback_sanitized_error`]). Consolidated here so the
/// two call sites cannot drift in how they classify an outage or phrase the
/// shared 503.
pub(super) fn sso_callback_pm_call_error(
    e: anyhow::Error,
    fallback_code: &'static str,
    fallback_message: &'static str,
) -> (StatusCode, Json<SsoError>) {
    let (status, code, message) = if pm_call_failed_unreachable(&e) {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "identity_provider_unavailable",
            "The identity provider is temporarily unavailable. Please try again.",
        )
    } else {
        (StatusCode::BAD_REQUEST, fallback_code, fallback_message)
    };
    sso_callback_sanitized_error(status, code, message, &e)
}

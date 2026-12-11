//! SSO cookie helpers (portal-session and `sso_state` browser-binding cookies).
//!
//! Split out of `sso/mod.rs` for navigability; the items below are re-exported
//! from the parent module so call sites and tests still reach them as
//! `routes::sso::{build_portal_session_cookie, build_sso_state_cookie,
//! extract_sso_state_cookie, sso_state_matches}`. Behaviour is unchanged.

use subtle::ConstantTimeEq;

use crate::extractors::auth::extract_cookie;

pub(super) fn build_portal_session_cookie(
    value: &str,
    max_age_seconds: i64,
) -> Result<String, &'static str> {
    // RFC 6265 cookie-octet allowlist: visible US-ASCII except `;` `,` `"` `\`
    // and whitespace.  Mirrors the guard in api-server's build_refresh_cookie so
    // both helpers are architecturally equivalent (P0-12 parity fix).
    if !value.is_empty()
        && !value.bytes().all(|b| {
            (0x21..=0x7E).contains(&b) && b != b';' && b != b',' && b != b'"' && b != b'\\'
        })
    {
        return Err("invalid session-token characters for Set-Cookie");
    }
    Ok(format!(
        "portal_session={value}; Path=/api/v1/sso; HttpOnly; Secure; SameSite=Strict; Max-Age={max_age_seconds}"
    ))
}

/// Name of the short-lived cookie binding a pending SSO login to the browser
/// that initiated it (login-CSRF defence, see `sso_login` / `sso_callback`).
const SSO_STATE_COOKIE: &str = "sso_state";

/// Build the `Set-Cookie` value for the `sso_state` browser-binding cookie.
///
/// `SameSite=Lax` (not `Strict`) is required: the cookie must be sent on the
/// cross-site top-level redirect back from the PM authorize page to the
/// callback. Path is scoped to the callback only. `value` is always a
/// server-generated UUID (or empty to clear), so no escaping is needed.
pub(super) fn build_sso_state_cookie(value: &str, max_age_seconds: i64) -> String {
    format!(
        "{SSO_STATE_COOKIE}={value}; Path=/api/v1/sso/callback; HttpOnly; Secure; SameSite=Lax; Max-Age={max_age_seconds}"
    )
}

/// Read the `sso_state` cookie from the request headers, if present.
pub(super) fn extract_sso_state_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    extract_cookie(headers, SSO_STATE_COOKIE)
}

/// Constant-time comparison of the `sso_state` cookie against the callback
/// `state`. An empty cookie never matches.
pub(super) fn sso_state_matches(cookie_value: &str, state: &str) -> bool {
    // `ct_eq` returns false on a length mismatch without comparing bytes.
    !cookie_value.is_empty() && bool::from(cookie_value.as_bytes().ct_eq(state.as_bytes()))
}

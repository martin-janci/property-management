//! SSO cookie helpers (portal-session and `sso_state` browser-binding cookies).
//!
//! Split out of `sso/mod.rs` for navigability; the items below are re-exported
//! from the parent module so call sites and tests still reach them as
//! `routes::sso::{build_portal_session_cookie, build_sso_state_cookie,
//! extract_sso_state_cookie, sso_state_matches}`. Behaviour is unchanged.

use subtle::ConstantTimeEq;

use crate::extractors::auth::extract_cookie;

/// Build a `Set-Cookie` header value for the `portal_session` cookie.
///
/// Centralized so the SSO callback and logout handlers always use identical
/// attributes.
///
/// ## Security attributes (P0-12 / gap-security-435-cookie-scope)
///
/// | Attribute      | Value              | Rationale                                  |
/// |---------------|--------------------|--------------------------------------------|
/// | `HttpOnly`    | always set         | Prevents JS access — XSS cannot steal the  |
/// |               |                    | token even if script runs on the page.      |
/// | `Secure`      | always set         | Cookie only sent over HTTPS.               |
/// | `SameSite`    | `Strict`           | Only sent on same-site requests; stops     |
/// |               |                    | CSRF via cross-site top-level navigations. |
/// | `Path`        | `/api/v1/sso`      | Scoped to SSO endpoints only — the cookie  |
/// |               |                    | is **not** sent on listing/search requests. |
///
/// Pass `max_age_seconds = 0` and `value = ""` to emit a clear-cookie header.
/// Build a `Set-Cookie` value for the `portal_session` cookie.
///
/// Returns `Err` if `value` contains characters that would allow cookie-header
/// injection (semicolons, CRLF, non-ASCII, etc.).  Empty value is allowed —
/// the clear-cookie path uses `value=""` with `max_age_seconds=0`.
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

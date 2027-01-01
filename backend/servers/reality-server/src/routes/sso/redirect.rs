//! SSO redirect-URI open-redirect guard (issue #820, P2).
//!
//! Validates a user-supplied `redirect_uri` against the configured
//! `AppConfig::allowed_redirect_origins` allowlist before the `/api/v1/sso/login`
//! handler threads it through the OAuth flow. Match is done on the URL's origin
//! (`scheme://host[:port]`) — the path, query, and fragment can be anything.
//!
//! Split out of `sso/mod.rs` for navigability; the two helpers below are
//! re-used from `sso/mod.rs` (via `use redirect::ensure_redirect_uri_allowed`)
//! and reached by the open-redirect unit tests as
//! `routes::sso::redirect::check_redirect_uri_allowed`.

use crate::state::AppState;

/// Validate a user-supplied `redirect_uri` against
/// `AppConfig::allowed_redirect_origins`.
///
/// Match is done on the URL's origin (`scheme://host[:port]`) — the path,
/// query, and fragment can be anything. Returns `Err(reason)` when the URL
/// is malformed, missing a host, or whose origin is not in the allowlist
/// (including the empty/None case, which means "no redirects accepted").
pub(super) fn ensure_redirect_uri_allowed(state: &AppState, raw: &str) -> Result<(), String> {
    let allowed = state
        .config
        .allowed_redirect_origins
        .as_deref()
        .unwrap_or(&[]);
    check_redirect_uri_allowed(raw, allowed)
}

/// Pure open-redirect guard for SSO redirect URIs (issue #820, P2).
///
/// Split out of [`ensure_redirect_uri_allowed`] so the security policy can be
/// exercised without constructing a full (DB-backed) `AppState`:
///
/// - Same-origin **relative** paths (`/dashboard`) are allowed unconditionally;
///   the browser resolves them against the trusted reality-web origin. Note
///   that protocol-relative URLs (`//evil.com`) — including the backslash-
///   obfuscated form (`/\evil.com`), which browsers normalise to `//evil.com`
///   — are NOT relative paths and fall through to allowlist matching.
/// - Absolute URLs must use `http`/`https` (blocks `javascript:`, `data:`,
///   `file:`, …) and their origin (`scheme://host[:port]`) must appear in
///   `allowed_origins`.
///
/// The relative-path decision is taken on a **browser-normalised** copy of the
/// input: browsers strip ASCII tab/newline/CR and treat `\` as `/` *before*
/// resolving a redirect target, so we must do the same. A literal check on the
/// raw bytes would miss a control char smuggled between the leading slash and a
/// backslash (`/<tab>\evil.com`), which the browser collapses to the foreign
/// authority `//evil.com` — an open-redirect bypass.
pub(super) fn check_redirect_uri_allowed(
    raw: &str,
    allowed_origins: &[String],
) -> Result<(), String> {
    // Normalise exactly as a browser does when resolving a Location/redirect
    // target: remove ASCII tab (U+0009), LF (U+000A) and CR (U+000D), then map
    // every backslash to a forward slash. The relative-path and allowlist
    // decisions below are taken on this normalised form so no control-char or
    // backslash obfuscation can smuggle a foreign authority past the check.
    let normalized: String = raw
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .map(|c| if c == '\\' { '/' } else { c })
        .collect();

    // Allow same-origin relative paths (e.g. "/dashboard") unconditionally —
    // the browser will resolve them against the reality-web origin that
    // initiated the flow, which by definition the user already trusts.
    //
    // After normalisation a leading "/" is a same-origin relative path ONLY
    // when the next char is not also "/": "//evil.com" (and its backslash /
    // control-char obfuscations, already collapsed above) resolve to a foreign
    // authority and must fall through to allowlist matching.
    if normalized.starts_with('/') && !normalized.starts_with("//") {
        return Ok(());
    }

    // Parse + gate on an http(s) scheme via the shared helper (blocks
    // javascript:, data:, file:, etc.), mapping its typed error back to the
    // exact reason strings this guard has always surfaced server-side.
    let parsed = match crate::util::url::parse_http_or_https_url(&normalized) {
        Ok(parsed) => parsed,
        Err(crate::util::url::UrlSchemeError::Parse(e)) => {
            return Err(format!("invalid URL: {}", e))
        }
        Err(crate::util::url::UrlSchemeError::BadScheme(other)) => {
            return Err(format!("scheme '{}' not allowed", other))
        }
    };
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL has no host".to_string())?;
    let origin = match parsed.port() {
        Some(p) => format!("{}://{}:{}", parsed.scheme(), host, p),
        None => format!("{}://{}", parsed.scheme(), host),
    };

    if allowed_origins.iter().any(|o| o == &origin) {
        Ok(())
    } else {
        Err(format!("origin '{}' is not in the allowlist", origin))
    }
}

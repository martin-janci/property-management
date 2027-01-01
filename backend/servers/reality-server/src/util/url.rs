//! Shared image/link URL hygiene for portal-rendered URLs (H7).
//!
//! A number of portal fields hold user-supplied URLs that later end up in
//! `<img src=>` / `<a href=>` on the frontend (agency `logo_url` /
//! `banner_url` / `watermark_url`, portal-user `profile_image_url`, listing
//! report attachment URLs). To block stored XSS we reject `javascript:`,
//! `data:`, `file:` and every other non-`http(s)` scheme, and cap the length
//! so a single field can't bloat DB rows / logs.
//!
//! This is an **XSS-focused scheme check** on a string that will be *rendered*
//! — deliberately distinct from the SSRF fetch validator in
//! [`common::url_validation`], which is for URLs the server will *fetch* and so
//! also blocks plain `http://` in production, private/cloud-metadata IPs, etc.
//! The two are not interchangeable: this one intentionally accepts
//! `http://localhost` and private hosts because those are never fetched
//! server-side, only echoed to a browser. Prior to this module the identical
//! check was copy-pasted into `routes::agency_branding`, `routes::users` and
//! `routes::reports`; keep the single copy here.
//!
//! The low-level "parse a string and reject any non-`http(s)` scheme" step is
//! factored into [`parse_http_or_https_url`], shared with the SSO
//! open-redirect guard in `routes::sso::redirect` (which layers its own
//! allowlist/origin policy on top). That guard previously re-implemented the
//! same `url::Url::parse` + scheme match inline.

/// Maximum accepted length (in characters) of an image/link URL field.
pub const MAX_IMAGE_OR_LINK_URL_LEN: usize = 2048;

/// Why [`parse_http_or_https_url`] rejected a string.
///
/// The variants carry the underlying detail (parse error / rejected scheme) so
/// each call site can keep mapping them to its *own* caller-facing message:
/// consolidating the parse-then-scheme logic here must not change any existing
/// error string. The image/link XSS check collapses both into generic,
/// non-reflecting messages (`"Invalid URL"` / `"URL scheme must be http or
/// https"`); the SSO open-redirect guard discloses the detail into a
/// server-side log (`"invalid URL: <ParseError>"` / `"scheme '<s>' not
/// allowed"`).
#[derive(Debug)]
pub enum UrlSchemeError {
    /// The string could not be parsed as a URL.
    Parse(url::ParseError),
    /// The URL parsed but its scheme is neither `http` nor `https`. Carries the
    /// rejected scheme for callers that name it.
    BadScheme(String),
}

/// Parse `s` as a URL and confirm its scheme is `http` or `https`, returning
/// the parsed [`url::Url`].
///
/// This is the single implementation of the "parse then gate on an http(s)
/// scheme" step shared by [`validate_image_or_link_url`] (image/link XSS
/// hygiene) and the SSO open-redirect guard in `routes::sso::redirect`. Each
/// caller layers its own length / allowlist / origin policy and its own
/// caller-facing error messages on top of the [`UrlSchemeError`] returned here,
/// so both behave exactly as they did before this was factored out.
pub fn parse_http_or_https_url(s: &str) -> Result<url::Url, UrlSchemeError> {
    let parsed = url::Url::parse(s).map_err(UrlSchemeError::Parse)?;
    match parsed.scheme() {
        "https" | "http" => Ok(parsed),
        other => Err(UrlSchemeError::BadScheme(other.to_string())),
    }
}

/// Validate a user-supplied URL that will be rendered in `<img src=>` /
/// `<a href=>` on the frontend.
///
/// Returns `Err` with a generic, caller-facing message when the URL is longer
/// than [`MAX_IMAGE_OR_LINK_URL_LEN`], fails to parse, or uses a scheme other
/// than `http`/`https`. The error string never echoes the rejected URL back
/// (reflected-XSS guard).
pub fn validate_image_or_link_url(s: &str) -> Result<(), String> {
    if s.chars().count() > MAX_IMAGE_OR_LINK_URL_LEN {
        return Err(format!(
            "URL must be at most {} characters",
            MAX_IMAGE_OR_LINK_URL_LEN
        ));
    }
    // Reuse the shared parse-then-scheme gate, collapsing its typed error into
    // the generic, non-reflecting messages this XSS check has always returned
    // (the error string must never echo the rejected URL back).
    match parse_http_or_https_url(s) {
        Ok(_) => Ok(()),
        Err(UrlSchemeError::Parse(_)) => Err("Invalid URL".to_string()),
        Err(UrlSchemeError::BadScheme(_)) => Err("URL scheme must be http or https".to_string()),
    }
}

/// Validate an optional, request-supplied image/link URL field, returning a
/// ready-to-use `(400, message)` tuple on failure.
///
/// A blank or absent value is accepted (the field is optional); a present,
/// non-empty value is run through [`validate_image_or_link_url`]. The error
/// message is generic and names only the field — it never echoes the rejected
/// URL back (reflected-XSS guard).
///
/// This is the single owner of the optional-URL-field check that was
/// previously copy-pasted into `routes::agency_branding` (as a private
/// `check_optional_url_field`) and inline into `routes::users`. Keep the one
/// copy here so the accept/skip/reject policy and the caller-facing message
/// stay identical across every portal field.
pub fn check_optional_image_or_link_url_field(
    value: &Option<String>,
    field: &'static str,
) -> Result<(), (axum::http::StatusCode, String)> {
    if let Some(s) = value.as_deref() {
        if !s.is_empty() && validate_image_or_link_url(s).is_err() {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                format!(
                    "{} must be a http(s) URL (max {} chars)",
                    field, MAX_IMAGE_OR_LINK_URL_LEN
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    #[test]
    fn parse_http_or_https_accepts_both_schemes() {
        assert_eq!(
            parse_http_or_https_url("https://example.com/x")
                .unwrap()
                .scheme(),
            "https"
        );
        assert_eq!(
            parse_http_or_https_url("http://localhost:3000/x")
                .unwrap()
                .scheme(),
            "http"
        );
    }

    #[test]
    fn parse_http_or_https_rejects_other_schemes_naming_the_scheme() {
        match parse_http_or_https_url("javascript:alert(1)") {
            Err(UrlSchemeError::BadScheme(s)) => assert_eq!(s, "javascript"),
            other => panic!("expected BadScheme, got {other:?}"),
        }
        match parse_http_or_https_url("file:///etc/passwd") {
            Err(UrlSchemeError::BadScheme(s)) => assert_eq!(s, "file"),
            other => panic!("expected BadScheme, got {other:?}"),
        }
    }

    #[test]
    fn parse_http_or_https_reports_parse_errors() {
        assert!(matches!(
            parse_http_or_https_url("not a url"),
            Err(UrlSchemeError::Parse(_))
        ));
    }

    #[test]
    fn accepts_https_url() {
        assert!(validate_image_or_link_url("https://example.com/logo.png").is_ok());
    }

    #[test]
    fn accepts_plain_http_url() {
        // Unlike the SSRF fetch validator, the XSS scheme check accepts plain
        // http:// (and localhost) — these URLs are only ever echoed to a
        // browser, never fetched server-side.
        assert!(validate_image_or_link_url("http://localhost:3000/img.png").is_ok());
    }

    #[test]
    fn rejects_javascript_scheme() {
        assert_eq!(
            validate_image_or_link_url("javascript:alert(1)"),
            Err("URL scheme must be http or https".to_string())
        );
    }

    #[test]
    fn rejects_data_scheme() {
        assert_eq!(
            validate_image_or_link_url("data:text/html,<script>alert(1)</script>"),
            Err("URL scheme must be http or https".to_string())
        );
    }

    #[test]
    fn rejects_file_scheme() {
        assert_eq!(
            validate_image_or_link_url("file:///etc/passwd"),
            Err("URL scheme must be http or https".to_string())
        );
    }

    #[test]
    fn rejects_unparseable_url() {
        assert_eq!(
            validate_image_or_link_url("not a url"),
            Err("Invalid URL".to_string())
        );
    }

    #[test]
    fn rejects_over_length_url() {
        let long = format!(
            "https://example.com/{}",
            "a".repeat(MAX_IMAGE_OR_LINK_URL_LEN)
        );
        assert_eq!(
            validate_image_or_link_url(&long),
            Err(format!(
                "URL must be at most {} characters",
                MAX_IMAGE_OR_LINK_URL_LEN
            ))
        );
    }

    #[test]
    fn accepts_url_at_length_boundary() {
        // Exactly MAX_IMAGE_OR_LINK_URL_LEN characters must pass (> is the cutoff).
        let base = "https://example.com/";
        let pad = MAX_IMAGE_OR_LINK_URL_LEN - base.chars().count();
        let at_limit = format!("{}{}", base, "a".repeat(pad));
        assert_eq!(at_limit.chars().count(), MAX_IMAGE_OR_LINK_URL_LEN);
        assert!(validate_image_or_link_url(&at_limit).is_ok());
    }

    #[test]
    fn optional_field_accepts_none() {
        assert!(check_optional_image_or_link_url_field(&None, "logo_url").is_ok());
    }

    #[test]
    fn optional_field_accepts_blank() {
        // An empty string is treated as "not provided" and skips validation.
        assert!(check_optional_image_or_link_url_field(&Some(String::new()), "logo_url").is_ok());
    }

    #[test]
    fn optional_field_accepts_valid_https() {
        assert!(check_optional_image_or_link_url_field(
            &Some("https://example.com/logo.png".to_string()),
            "logo_url"
        )
        .is_ok());
    }

    #[test]
    fn optional_field_rejects_dangerous_scheme_with_generic_field_message() {
        // The error names the field but never echoes the rejected URL back
        // (reflected-XSS guard), and preserves the exact message the inline
        // call sites used before consolidation.
        let err = check_optional_image_or_link_url_field(
            &Some("javascript:alert(1)".to_string()),
            "profile_image_url",
        )
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert_eq!(
            err.1,
            "profile_image_url must be a http(s) URL (max 2048 chars)"
        );
        assert!(!err.1.contains("javascript"));
    }

    #[test]
    fn optional_field_rejects_over_length_url() {
        let long = Some(format!(
            "https://example.com/{}",
            "a".repeat(MAX_IMAGE_OR_LINK_URL_LEN)
        ));
        let err = check_optional_image_or_link_url_field(&long, "banner_url").unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert_eq!(err.1, "banner_url must be a http(s) URL (max 2048 chars)");
    }
}

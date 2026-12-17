//! Cross-server PM-call error → HTTP response policy.
//!
//! **Decision note:** [`docs/api/error-sanitize-policy.md`].
//!
//! An *unknown FK* — a foreign-key reference carried in already-validated
//! request input that points at a row which does not exist — is a **client**
//! error, not a server fault. Postgres rejects the write with SQLSTATE `23503`
//! (a foreign-key violation). Left to a handler's generic error arm that
//! violation surfaces either as a `500` (misclassifying a client mistake as a
//! server fault) or as a raw DB error body that leaks the constraint / table
//! names.
//!
//! PR #4127 fixed this for `POST /portfolio-analytics/trends` (`record_trend`)
//! by validating the `metric_name` FK up front and returning a typed
//! `400 UNKNOWN_METRIC`. The inline `db_error` helper in
//! `api-server/src/routes/budgets.rs` independently reached the same shape
//! (`23503` → `400 INVALID_REFERENCE`). This module hoists that behaviour into
//! one canonical helper so **every** handler on both servers (api-server and
//! reality-server, which both depend on `api-core`) can apply the policy with a
//! single `map_err`, instead of each route re-deriving — or forgetting — it.
//!
//! The policy, in one line: *any unknown FK from validated input becomes a
//! typed `400`, never a `500` or a raw DB error body.*

use axum::{http::StatusCode, Json};
use common::errors::{sanitized_db_error, ErrorResponse};

/// Typed error code for an unknown / dangling foreign-key reference in
/// otherwise-validated input. Matches the long-standing `budgets.rs`
/// convention so clients see one stable code across every route.
pub const INVALID_REFERENCE: &str = "INVALID_REFERENCE";

/// Whether a [`sqlx::Error`] is a Postgres foreign-key violation
/// (SQLSTATE `23503`).
///
/// Detection is by the **structured** [`sqlx::error::ErrorKind`] that sqlx maps
/// from the SQLSTATE code — never the human-readable message text, which drifts
/// across driver / Postgres releases and is therefore unsafe to match on.
pub fn is_foreign_key_violation(e: &sqlx::Error) -> bool {
    matches!(
        e.as_database_error().map(|db| db.kind()),
        Some(sqlx::error::ErrorKind::ForeignKeyViolation)
    )
}

/// Map a repository / database ("PM-call") error to a client-facing response
/// per the unknown-FK sanitization policy:
///
/// * a foreign-key violation (SQLSTATE `23503`) → typed
///   `400 INVALID_REFERENCE` with a fixed, non-leaking message
///   (`"A referenced record does not exist"`). The reference came from
///   already-validated input, so this is a client error, not a `500`;
/// * every other error → the shared sanitized `500 DATABASE_ERROR`
///   ([`common::errors::sanitized_db_error`]), which logs the full error
///   server-side and returns a fixed generic body.
///
/// In neither branch does any raw driver text (SQL, table, column or constraint
/// names) reach the client.
///
/// `context` is a short description of the failing operation
/// (e.g. `"record trend"`); it is written to the server-side log only and is
/// never returned to the client.
///
/// # Example
///
/// ```ignore
/// state
///     .some_repo
///     .insert(org_id, req)
///     .await
///     .map_err(|e| api_core::errors::sanitized_pm_call_error("insert thing", &e))?;
/// ```
pub fn sanitized_pm_call_error(
    context: &str,
    e: &sqlx::Error,
) -> (StatusCode, Json<ErrorResponse>) {
    if is_foreign_key_violation(e) {
        // Logged at warn (not error): a client supplied a reference to a row
        // that does not exist. The full error — including the constraint name —
        // stays server-side; only the fixed typed body reaches the caller.
        tracing::warn!(
            error = %e,
            context = context,
            "unknown foreign-key reference in validated input -> 400 INVALID_REFERENCE"
        );
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new(
                INVALID_REFERENCE,
                "A referenced record does not exist",
            )),
        );
    }
    sanitized_db_error(context, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal [`sqlx::error::DatabaseError`] so the FK branch can be
    /// exercised without a live Postgres. Mirrors the `MockDbError` used in
    /// reality-server's `util::errors` tests. `sqlx::error::ErrorKind` is
    /// neither `Copy` nor `Clone`, so the mock stores a small marker and
    /// reconstructs the real `ErrorKind` on demand in `kind()`.
    #[derive(Debug, Clone, Copy)]
    enum MockKind {
        ForeignKey,
        Unique,
        Check,
    }

    #[derive(Debug)]
    struct MockDbError {
        kind: MockKind,
        code: &'static str,
        constraint: Option<&'static str>,
    }

    impl std::fmt::Display for MockDbError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            // Deliberately carries schema detail a raw boundary would leak, to
            // prove the helper never echoes it to the client.
            f.write_str(
                "error returned from database: insert or update on table \
                 \"portfolio_trends\" violates foreign key constraint \
                 \"portfolio_trends_metric_name_fkey\"",
            )
        }
    }

    impl std::error::Error for MockDbError {}

    impl sqlx::error::DatabaseError for MockDbError {
        fn message(&self) -> &str {
            "mock database error"
        }
        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(std::borrow::Cow::Borrowed(self.code))
        }
        fn constraint(&self) -> Option<&str> {
            self.constraint
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            match self.kind {
                MockKind::ForeignKey => sqlx::error::ErrorKind::ForeignKeyViolation,
                MockKind::Unique => sqlx::error::ErrorKind::UniqueViolation,
                MockKind::Check => sqlx::error::ErrorKind::CheckViolation,
            }
        }
    }

    fn db_err(kind: MockKind, code: &'static str, constraint: Option<&'static str>) -> sqlx::Error {
        sqlx::Error::Database(Box::new(MockDbError {
            kind,
            code,
            constraint,
        }))
    }

    #[test]
    fn foreign_key_violation_is_detected_by_kind_not_message() {
        let fk = db_err(
            MockKind::ForeignKey,
            "23503",
            Some("portfolio_trends_metric_name_fkey"),
        );
        assert!(is_foreign_key_violation(&fk));

        // Non-FK driver errors and non-driver errors are not FK violations.
        assert!(!is_foreign_key_violation(&db_err(
            MockKind::Unique,
            "23505",
            None
        )));
        assert!(!is_foreign_key_violation(&db_err(
            MockKind::Check,
            "23514",
            None
        )));
        assert!(!is_foreign_key_violation(&sqlx::Error::RowNotFound));
        assert!(!is_foreign_key_violation(&sqlx::Error::PoolClosed));
    }

    /// The policy's core contract: an unknown FK becomes a typed `400
    /// INVALID_REFERENCE` with a fixed, non-leaking body — never a `500`, never
    /// the raw constraint / table names.
    #[test]
    fn unknown_fk_maps_to_typed_400_without_leaking_db_internals() {
        let fk = db_err(
            MockKind::ForeignKey,
            "23503",
            Some("portfolio_trends_metric_name_fkey"),
        );
        let (status, Json(body)) = sanitized_pm_call_error("record trend", &fk);

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.code, "INVALID_REFERENCE");
        assert_eq!(body.message, "A referenced record does not exist");

        // No Postgres schema internals may leak into the client-facing body.
        let rendered = serde_json::to_string(&body).expect("serialize error body");
        for needle in [
            "portfolio_trends",
            "portfolio_trends_metric_name_fkey",
            "foreign key constraint",
            "23503",
            "violates",
        ] {
            assert!(
                !rendered.contains(needle),
                "response body leaked DB internal `{needle}`: {rendered}"
            );
        }
    }

    /// Every non-FK error falls through to the shared sanitized `500` — a
    /// genuine DB/infra fault must NOT be misreported as a client `400`, and
    /// still must not leak raw detail.
    #[test]
    fn non_fk_errors_fall_through_to_sanitized_500() {
        // A unique violation is a different class — not an unknown FK.
        let unique = db_err(MockKind::Unique, "23505", Some("some_unique_key"));
        let (status, Json(body)) = sanitized_pm_call_error("insert thing", &unique);
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body.code, "DATABASE_ERROR");
        assert_ne!(body.code, "INVALID_REFERENCE");

        // A pool/connection failure (genuine infra fault) also stays a 500.
        let (status, Json(body)) =
            sanitized_pm_call_error("acquire conn", &sqlx::Error::PoolClosed);
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body.code, "DATABASE_ERROR");

        let rendered = serde_json::to_string(&body).expect("serialize error body");
        assert!(
            !rendered.contains("some_unique_key"),
            "sanitized 500 leaked detail: {rendered}"
        );
    }
}

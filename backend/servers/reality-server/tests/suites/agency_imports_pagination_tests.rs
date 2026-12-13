//! Pagination regression tests for the agency import-history surface
//! (`reality-server/src/routes/agency_imports.rs`, `GET
//! /api/v1/agencies/{id}/imports`).
//!
//! The list query caps the page at `LIMIT 100`. The response `total` must be
//! the full count of matching rows (same `agency_id` filter, ignoring the
//! `LIMIT`) so clients can page — not the length of the returned page. Before
//! the fix the handler set `total = rows.len() as i64`, so once an agency had
//! more than 100 jobs the reported `total` saturated at 100 (the capped page
//! length), hiding the remaining rows from any paging client.
//!
//! Both cases share one scenario (owner + agency + N jobs + mounted router),
//! built once via [`setup_history_scenario`], and assert the page shape through
//! [`assert_jobs_page`]. Keep new pagination cases on those two helpers so this
//! suite does not re-grow the per-test boilerplate it was refactored out of.

use crate::common::{make_app_state, mint_token, send_read};
use axum::{http::Method, Router};
use reality_server::routes;
use sqlx::PgPool;
use uuid::Uuid;

/// Mount only the agency-imports sub-router at its production path so the
/// `{id}` path parameter resolves exactly as in `main.rs`.
fn agency_imports_router(pool: PgPool) -> Router {
    let state = make_app_state(pool);
    Router::new()
        .nest(
            "/api/v1/agencies/{id}/imports",
            routes::agency_imports::router(),
        )
        .with_state(state)
}

/// Seed a platform user and return its id.
async fn seed_user(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ($1, 'hash', $2, 'active', NOW(), 'platform')
        RETURNING id
        "#,
    )
    .bind(format!("{tag}@agency-imports-pg.test"))
    .bind(format!("AgencyImportsPG {tag}"))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_user({tag}): {e}"))
}

/// Seed an agency with `user_id` as an active `owner` member and return the
/// agency id.
async fn seed_agency_with_member(pool: &PgPool, user_id: Uuid, tag: &str) -> Uuid {
    let agency_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO reality_agencies (name, slug, email)
        VALUES ($1, $2, $3)
        RETURNING id
        "#,
    )
    .bind(format!("Agency {tag}"))
    .bind(format!("agency-{tag}"))
    .bind(format!("{tag}@agency-imports-pg.test"))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_agency({tag}): {e}"));
    sqlx::query(
        "INSERT INTO reality_agency_members (agency_id, user_id, role) VALUES ($1, $2, 'owner')",
    )
    .bind(agency_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_agency_membership({tag}): {e}"));
    agency_id
}

/// Bulk-seed `n` import jobs owned by `user_id` and scoped to `agency_id`.
async fn seed_agency_import_jobs(pool: &PgPool, agency_id: Uuid, user_id: Uuid, n: i32) {
    sqlx::query(
        "INSERT INTO portal_import_jobs (agency_id, user_id, source_type) \
         SELECT $1, $2, 'csv' FROM generate_series(1, $3)",
    )
    .bind(agency_id)
    .bind(user_id)
    .bind(n)
    .execute(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_agency_import_jobs({n}): {e}"));
}

/// Materialise a full import-history scenario for `tag`: a platform owner, an
/// agency it owns, `jobs` import rows scoped to that agency, and the
/// agency-imports router mounted at its production path. Returns the mounted
/// `app`, a bearer `token` for the owner, and the `agency_id` to build the
/// request path from. This is the single setup both pagination cases share — a
/// new case adds its request/assertions on top, not another copy of the seed
/// boilerplate.
async fn setup_history_scenario(pool: PgPool, tag: &str, jobs: i32) -> (Router, String, Uuid) {
    let user = seed_user(&pool, tag).await;
    let agency_id = seed_agency_with_member(&pool, user, tag).await;
    seed_agency_import_jobs(&pool, agency_id, user, jobs).await;
    let token = mint_token(user);
    let app = agency_imports_router(pool);
    (app, token, agency_id)
}

/// Assert the import-history response holds `expected_page_len` rows in `jobs`
/// while `total` reports `expected_total` — the paging contract both cases
/// pin: the page is capped at `LIMIT 100`, but `total` is the full match count.
fn assert_jobs_page(body: &serde_json::Value, expected_page_len: usize, expected_total: i64) {
    let page_len = body["jobs"].as_array().expect("jobs array").len();
    let total = body["total"].as_i64().expect("total i64");
    assert_eq!(
        page_len, expected_page_len,
        "page must hold {expected_page_len} rows (LIMIT 100 cap), got {page_len}"
    );
    assert_eq!(
        total, expected_total,
        "total must be the full match count ({expected_total}), not the page length ({page_len})"
    );
}

// Regression: `total` must be the full match count, not the capped page length.
// With 101 agency jobs and a hard `LIMIT 100` on the page query, the page holds
// 100 rows but `total` must report 101.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_import_history_total_is_full_count_not_page_len(pool: PgPool) {
    let (app, token, agency_id) = setup_history_scenario(pool, "total-count", 101).await;

    let path = format!("/api/v1/agencies/{agency_id}/imports");
    let (status, body) = send_read(&app, Method::GET, &path, Some(&token)).await;
    assert!(status.is_success(), "expected 2xx, got {status}");

    assert_jobs_page(&body, 100, 101);
}

// Regression: an explicit, oversized `?limit=` must be clamped to the
// documented `MAX_LIST_LIMIT` (100) ceiling before it reaches SQL — an
// unbounded page size is a resource-exhaustion vector. The sibling
// user-scoped endpoint pins this in
// `imports_happy_path_tests::list_import_jobs_over_max_limit_is_capped_at_100`;
// this is the agency-scoped mirror. With 101 jobs and `?limit=100000` the page
// must hold 100 rows (not all 101), while `total` still reports the full 101.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_import_history_over_max_limit_is_capped_at_100(pool: PgPool) {
    let (app, token, agency_id) = setup_history_scenario(pool, "over-max-limit", 101).await;

    let path = format!("/api/v1/agencies/{agency_id}/imports?limit=100000");
    let (status, body) = send_read(&app, Method::GET, &path, Some(&token)).await;
    assert!(status.is_success(), "expected 2xx, got {status}");

    assert_jobs_page(&body, 100, 101);
}

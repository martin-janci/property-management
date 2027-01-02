//! Route-level pagination-clamp regression test for
//! `GET /api/v1/predictive-maintenance/equipment`
//! (`routes/predictive_maintenance.rs::list_equipment`).
//!
//! The handler accepts a client-supplied `?limit=N` and passes it into the
//! repository's SQL `LIMIT`. Every *sibling* list handler in that file already
//! routes `limit` through `clamp_limit(..)` (`[1, MAX_PAGE_LIMIT]`), but
//! `list_equipment` shipped without the clamp, so `?limit=1000000` produced an
//! unbounded `LIMIT` — a full-table scan a caller can trigger at will (a cheap
//! denial-of-service).
//!
//! This test pins the clamp at the route boundary: it seeds more equipment than
//! `MAX_PAGE_LIMIT` (100) and asserts that a hostile `?limit=1000000` returns at
//! most `MAX_PAGE_LIMIT` rows. On `dev` before the fix the handler returns every
//! seeded row (> 100) and this test fails; with the clamp it returns exactly 100.
//!
//! # Harness
//!
//! `create_authenticated_user_with_org` registers + logs in a user as an active
//! `org_admin` of a fresh org so `ValidatedTenantExtractor` resolves the tenant;
//! `list_equipment` derives the authoritative org from `rls.tenant_id()`. Every
//! request carries `.bearer(token)` + `.tenant(org_id)`. Equipment rows are
//! seeded directly (the test pool bypasses RLS, mirroring the sibling
//! `predictive_maintenance_photos_idor_tests` seeding).

#![allow(dead_code)]

use axum::http::StatusCode;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{create_authenticated_user_with_org, TestApp, TestUser};

const BASE: &str = "/api/v1/predictive-maintenance";

/// Mirror of `routes::pagination::MAX_PAGE_LIMIT` (that module is crate-private,
/// so the integration binary can't import it). If the production constant moves,
/// this must move with it.
const MAX_PAGE_LIMIT: usize = 100;

/// Seed a building in `org_id`.
async fn seed_building(pool: &PgPool, org_id: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO buildings (organization_id, name, street, city, postal_code, country)
           VALUES ($1, 'PM Clamp Building', 'PM St 1', 'Bratislava', '81101', 'Slovakia')
           RETURNING id"#,
    )
    .bind(org_id)
    .fetch_one(pool)
    .await
    .expect("seed building")
}

/// Bulk-seed `count` equipment rows for `org_id`/`building_id` in one statement.
async fn seed_equipment(pool: &PgPool, org_id: Uuid, building_id: Uuid, count: i32) {
    sqlx::query(
        r#"INSERT INTO equipment_registry
               (organization_id, building_id, name, equipment_type, status)
           SELECT $1, $2, 'eq-' || g, 'hvac', 'operational'
           FROM generate_series(1, $3) g"#,
    )
    .bind(org_id)
    .bind(building_id)
    .bind(count)
    .execute(pool)
    .await
    .expect("seed equipment rows");
}

/// A hostile `?limit` far above `MAX_PAGE_LIMIT` must be clamped to
/// `MAX_PAGE_LIMIT` rows, not returned verbatim (unbounded-pagination DoS).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_equipment_limit_above_max_clamps_to_hundred(pool: PgPool) {
    let app = TestApp::new(pool.clone()).await;
    let (token, org_id) =
        create_authenticated_user_with_org(&app, &TestUser::new(), "pmclamp1").await;
    let building_id = seed_building(&pool, org_id).await;

    // One more than MAX_PAGE_LIMIT, so an unclamped LIMIT returns a strictly
    // larger slice than a clamped one — the two outcomes are distinguishable.
    let seeded = (MAX_PAGE_LIMIT + 1) as i32;
    seed_equipment(&pool, org_id, building_id, seeded).await;

    let uri = format!("{BASE}/equipment?limit=1000000");
    let resp = app
        .execute(app.get(&uri).bearer(&token).tenant(org_id).build())
        .await;
    assert_eq!(resp.status, StatusCode::OK, "body: {}", resp.text());

    let body: Value = resp.json();
    let rows = body.as_array().expect("equipment list is a JSON array");
    assert!(
        rows.len() <= MAX_PAGE_LIMIT,
        "?limit=1000000 must be clamped to at most {MAX_PAGE_LIMIT} rows, got {} (of {seeded} seeded)",
        rows.len()
    );
}

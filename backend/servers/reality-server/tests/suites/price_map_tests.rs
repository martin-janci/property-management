//! Behaviour tests for GET /api/v1/price-map.

use crate::common;

use axum::{http::Method, Router};
use reality_server::routes;
use sqlx::PgPool;

fn price_map_router(pool: PgPool) -> Router {
    common::ensure_test_env();
    let state = common::make_app_state(pool);
    Router::new()
        .nest("/api/v1/price-map", routes::price_map::router())
        .with_state(state)
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn get_price_map_returns_200(pool: PgPool) {
    let router = price_map_router(pool);
    let status = common::send(&router, Method::GET, "/api/v1/price-map", None).await;
    assert_eq!(status, axum::http::StatusCode::OK);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn get_price_map_with_filters_returns_200(pool: PgPool) {
    let router = price_map_router(pool);
    let status = common::send(
        &router,
        Method::GET,
        "/api/v1/price-map?transaction_type=sale&property_type=apartment",
        None,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
}

/// IG3 regression — unthrottled aggregation DoS.
///
/// `GET /api/v1/price-map` is public and unauthenticated, and every cache MISS
/// runs an expensive full-table double-CTE aggregation over `listings`. The
/// in-process result cache only bounds *memory*: an anonymous caller rotating
/// distinct query params (`city`, `property_type`, …) produces a fresh cache
/// key — hence a fresh full-table aggregation — on every request, so the cache
/// never throttles the DB-CPU cost. A per-IP rate limit (mirroring the sibling
/// anonymous inquiry / view / login throttles) must answer a flood with HTTP
/// 429 before the aggregation runs.
///
/// Before the fix the endpoint had no throttle, so a burst of requests all
/// returned 200 and this test fails. After the fix the burst exceeds
/// `PRICE_MAP_RATE_LIMIT_RPM` for the shared bucket and at least one request is
/// rejected with 429, while the first (within quota) still succeeds.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn price_map_rate_limited_under_anonymous_flood(pool: PgPool) {
    let router = price_map_router(pool);

    // No X-Forwarded-For header is sent by the test client, so every request
    // collapses into the single shared "unknown" per-IP bucket and is counted
    // against one budget — exactly the flood this throttle must stop.
    let first = common::send(&router, Method::GET, "/api/v1/price-map", None).await;
    assert_eq!(
        first,
        axum::http::StatusCode::OK,
        "the first (within-quota) request must still succeed"
    );

    // Fire comfortably past the default per-minute quota (burst == rpm). Once
    // throttled, the 429 is returned BEFORE the DB aggregation, so the surplus
    // requests are cheap. At least one must be rejected.
    let mut saw_429 = false;
    for _ in 0..200 {
        let status = common::send(&router, Method::GET, "/api/v1/price-map", None).await;
        if status == axum::http::StatusCode::TOO_MANY_REQUESTS {
            saw_429 = true;
            break;
        }
    }
    assert!(
        saw_429,
        "an anonymous flood on the unauthenticated price-map aggregation must be throttled with HTTP 429"
    );
}

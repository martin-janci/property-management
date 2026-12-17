//! Payload-level tests for the favorite-alert inbox HTTP surface
//! (`reality-server/src/routes/favorites.rs` — the `/alerts*` routes).
//!
//! The existing `favorites_happy_path_tests.rs` only drives the alert routes
//! to an empty-state `2xx`, and `favorites_authz_tests.rs` only asserts the
//! 401/non-401 auth boundary. Neither asserts what the inbox actually returns
//! once alerts exist. This suite closes that gap by seeding rows directly into
//! `favorite_alert_queue` and exercising the three read/mutate behaviors a
//! client depends on:
//!
//! * `GET /alerts` — returns the seeded alerts newest-first with a matching
//!   `unread_count` and the default `limit`/`offset`, and clamps `limit` to
//!   `[1, 200]`.
//! * `POST /alerts/read-all` — reports how many *pending* alerts it flipped
//!   (already-`sent` rows are not recounted) and leaves `unread_count` at zero.
//! * `POST /alerts/{id}/read` — 204 for an owned pending alert, idempotent 204
//!   on a second mark, 404 for an unknown id.
//!
//! `#[sqlx::test]` connects as the Postgres SUPERUSER, which bypasses the
//! `favorite_alert_queue` FORCE-RLS policy, so rows can be seeded and read back
//! without setting a tenant context (same pattern as the delete-owner-scoped
//! test in `notification_settings_tests.rs`). These are behavioral assertions,
//! not RLS-isolation ones.

#![allow(dead_code)]

use crate::common::{make_app_state, mint_token, send, send_read};
use axum::{http::Method, Router};
use reality_server::routes;
use sqlx::PgPool;
use uuid::Uuid;

fn favorites_router(pool: PgPool) -> Router {
    let state = make_app_state(pool);
    Router::new()
        .nest("/api/v1/favorites", routes::favorites::router())
        .with_state(state)
}

async fn seed_user(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ($1, 'hash', $2, 'active', NOW(), 'public')
        RETURNING id
        "#,
    )
    .bind(format!("{tag}@fav-alerts-inbox.test"))
    .bind(format!("FavInbox {tag}"))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_user({tag}): {e}"))
}

async fn seed_listing(pool: &PgPool, tag: &str, owner: Uuid) -> Uuid {
    let org = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO organizations (name, slug, contact_email, status)
        VALUES ($1, $2, $3, 'active')
        RETURNING id
        "#,
    )
    .bind(format!("Inbox Org {tag}"))
    .bind(format!("inbox-org-{tag}"))
    .bind(format!("{tag}@inbox-org.test"))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_org({tag}): {e}"));

    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listings
            (organization_id, created_by, status, transaction_type,
             title, property_type, price, currency,
             street, city, postal_code, country)
        VALUES ($1, $2, 'active', 'sale',
                'Inbox Listing', 'apartment', 150000.00, 'EUR',
                'Inbox Street 1', 'Bratislava', '81101', 'SK')
        RETURNING id
        "#,
    )
    .bind(org)
    .bind(owner)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_listing({tag}): {e}"))
}

async fn seed_favorite(pool: &PgPool, user_id: Uuid, listing_id: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO portal_favorites (user_id, listing_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(user_id)
    .bind(listing_id)
    .fetch_one(pool)
    .await
    .expect("seed_favorite failed")
}

/// Insert one price-change alert straight into the queue with an explicit
/// `status`, `created_at` and `source_changed_at` (the latter kept distinct so
/// the `idx_favorite_alert_queue_price_dedupe` unique index never collides when
/// a test seeds several price-change rows on one favorite).
#[allow(clippy::too_many_arguments)]
async fn seed_alert(
    pool: &PgPool,
    favorite_id: Uuid,
    user_id: Uuid,
    listing_id: Uuid,
    new_price: i64,
    status: &str,
    created_at: &str,
) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO favorite_alert_queue (
            favorite_id, user_id, listing_id, alert_type,
            old_price, new_price, currency, status, source_changed_at, created_at
        )
        VALUES ($1, $2, $3, 'price_change', 150000, $4, 'EUR', $5, $6::timestamptz, $6::timestamptz)
        RETURNING id
        "#,
    )
    .bind(favorite_id)
    .bind(user_id)
    .bind(listing_id)
    .bind(new_price)
    .bind(status)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .expect("seed_alert failed")
}

// ── GET /alerts — payload + ordering + unread_count ──────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_favorite_alerts_returns_seeded_alerts_newest_first(pool: PgPool) {
    let user = seed_user(&pool, "list-data").await;
    let listing = seed_listing(&pool, "list-data", user).await;
    let favorite = seed_favorite(&pool, user, listing).await;

    // Older alert (new_price 140k) then a newer one (new_price 130k).
    seed_alert(
        &pool,
        favorite,
        user,
        listing,
        140000,
        "pending",
        "2026-01-01T10:00:00Z",
    )
    .await;
    seed_alert(
        &pool,
        favorite,
        user,
        listing,
        130000,
        "pending",
        "2026-02-01T10:00:00Z",
    )
    .await;

    let token = mint_token(user);
    let app = favorites_router(pool);
    let (status, body) =
        send_read(&app, Method::GET, "/api/v1/favorites/alerts", Some(&token)).await;

    assert_eq!(status, 200);
    let alerts = body["alerts"].as_array().expect("alerts array");
    assert_eq!(alerts.len(), 2, "both seeded alerts must be returned");
    assert_eq!(
        body["unread_count"], 2,
        "two pending alerts => unread_count 2"
    );
    assert_eq!(body["limit"], 100, "default limit is echoed");
    assert_eq!(body["offset"], 0, "default offset is echoed");

    // ORDER BY created_at DESC => the February (newer) alert comes first. Its
    // new_price is 130000; the older one is 140000. `new_price` is a `Decimal`,
    // which may serialize as a JSON number or a string depending on the serde
    // repr, so read it tolerantly.
    let price = |v: &serde_json::Value| -> f64 {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
            .unwrap_or_else(|| panic!("new_price not numeric: {v}"))
    };
    assert_eq!(
        price(&alerts[0]["new_price"]),
        130000.0,
        "newest-first: the February alert (new_price 130000) must be first"
    );
    assert_eq!(
        price(&alerts[1]["new_price"]),
        140000.0,
        "the older January alert (new_price 140000) must be second"
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_favorite_alerts_clamps_limit(pool: PgPool) {
    let user = seed_user(&pool, "clamp").await;
    let token = mint_token(user);
    let app = favorites_router(pool);

    // Above the max (200) is clamped down to 200.
    let (status, body) = send_read(
        &app,
        Method::GET,
        "/api/v1/favorites/alerts?limit=9999",
        Some(&token),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["limit"], 200, "limit above max is clamped to 200");

    // Below the min (1) is clamped up to 1.
    let (status, body) = send_read(
        &app,
        Method::GET,
        "/api/v1/favorites/alerts?limit=0",
        Some(&token),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["limit"], 1, "limit below min is clamped to 1");
}

// ── POST /alerts/read-all — marked_read count + unread_count zeroed ──────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn mark_all_favorite_alerts_read_counts_only_pending(pool: PgPool) {
    let user = seed_user(&pool, "read-all").await;
    let listing = seed_listing(&pool, "read-all", user).await;
    let favorite = seed_favorite(&pool, user, listing).await;

    // Two pending + one already-sent. read-all must flip only the two pending.
    seed_alert(
        &pool,
        favorite,
        user,
        listing,
        140000,
        "pending",
        "2026-01-01T10:00:00Z",
    )
    .await;
    seed_alert(
        &pool,
        favorite,
        user,
        listing,
        130000,
        "pending",
        "2026-02-01T10:00:00Z",
    )
    .await;
    seed_alert(
        &pool,
        favorite,
        user,
        listing,
        120000,
        "sent",
        "2026-03-01T10:00:00Z",
    )
    .await;

    let token = mint_token(user);
    let app = favorites_router(pool);

    let (status, body) = send_read(
        &app,
        Method::POST,
        "/api/v1/favorites/alerts/read-all",
        Some(&token),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["marked_read"], 2,
        "only the two pending alerts are flipped; the already-sent one is not recounted"
    );

    // Inbox still lists all three rows, but nothing is unread anymore.
    let (status, body) =
        send_read(&app, Method::GET, "/api/v1/favorites/alerts", Some(&token)).await;
    assert_eq!(status, 200);
    assert_eq!(body["alerts"].as_array().unwrap().len(), 3);
    assert_eq!(
        body["unread_count"], 0,
        "after read-all no pending alerts remain"
    );
}

// ── POST /alerts/{id}/read — 204, idempotent, 404 ───────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn mark_favorite_alert_read_route_is_idempotent_and_404s_unknown(pool: PgPool) {
    let user = seed_user(&pool, "mark-one").await;
    let listing = seed_listing(&pool, "mark-one", user).await;
    let favorite = seed_favorite(&pool, user, listing).await;
    let alert = seed_alert(
        &pool,
        favorite,
        user,
        listing,
        130000,
        "pending",
        "2026-02-01T10:00:00Z",
    )
    .await;

    let token = mint_token(user);
    let app = favorites_router(pool);

    // First mark flips pending -> sent: 204.
    let first = send(
        &app,
        Method::POST,
        &format!("/api/v1/favorites/alerts/{alert}/read"),
        Some(&token),
    )
    .await;
    assert_eq!(first, 204, "first mark of an owned pending alert is 204");

    // Second mark is idempotent — already read, still 204 (not a surprising 404).
    let second = send(
        &app,
        Method::POST,
        &format!("/api/v1/favorites/alerts/{alert}/read"),
        Some(&token),
    )
    .await;
    assert_eq!(second, 204, "re-marking an already-read alert stays 204");

    // Unknown id (no existence leak) -> 404.
    let unknown = Uuid::new_v4();
    let missing = send(
        &app,
        Method::POST,
        &format!("/api/v1/favorites/alerts/{unknown}/read"),
        Some(&token),
    )
    .await;
    assert_eq!(missing, 404, "an unknown alert id is 404");
}

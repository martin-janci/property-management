//! Happy-path 2xx tests for the favorites surface
//! (`reality-server/src/routes/favorites.rs`) — BIT-344 Wave 6.
//!
//! Complements `favorites_authz_tests.rs` (which only asserts 401/403) by
//! driving every endpoint to a successful 2xx outcome.
//!
//! Auth model: the favorites endpoints use `PortalPrincipal` (GH #1300), which
//! admits any authenticated principal kind without a tenant or org membership.
//! Most tests seed a `platform` user; `public_portal_user_*` below pins that a
//! plain `public` portal user (no `organization_members` row) is admitted too —
//! under the old `RequestPrincipal` it got 403 "tenant not resolved". After migration
//! 00148 (`portal_users` dropped, FKs retargeted to `users`), that same
//! `users` row also owns the `portal_favorites` data.

use crate::common::{make_app_state, mint_token, send, send_json};
use axum::{http::Method, Router};
use db::repositories::RealityPortalRepository;
use reality_server::routes;
use serde_json::json;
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
        VALUES ($1, 'hash', $2, 'active', NOW(), 'platform')
        RETURNING id
        "#,
    )
    .bind(format!("{tag}@favorites-hp.test"))
    .bind(format!("FavoritesHP {tag}"))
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
    .bind(format!("Fav Org {tag}"))
    .bind(format!("fav-org-{tag}"))
    .bind(format!("{tag}@fav-org.test"))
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
                'Fav Listing', 'apartment', 120000.00, 'EUR',
                'Test Street 9', 'Bratislava', '81101', 'SK')
        RETURNING id
        "#,
    )
    .bind(org)
    .bind(owner)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_listing({tag}): {e}"))
}

async fn seed_favorite(pool: &PgPool, user_id: Uuid, listing_id: Uuid) {
    sqlx::query("INSERT INTO portal_favorites (user_id, listing_id) VALUES ($1, $2)")
        .bind(user_id)
        .bind(listing_id)
        .execute(pool)
        .await
        .expect("seed_favorite failed");
}

// ── list_favorites (GET /) ───────────────────────────────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_favorites_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "list").await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send(&app, Method::GET, "/api/v1/favorites", Some(&token)).await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// ── list_favorite_alerts (GET /alerts) ───────────────────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_favorite_alerts_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "alerts").await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send(&app, Method::GET, "/api/v1/favorites/alerts", Some(&token)).await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// ── mark_all_favorite_alerts_read (POST /alerts/read-all) ────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn mark_all_favorite_alerts_read_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "mark-all").await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send(
        &app,
        Method::POST,
        "/api/v1/favorites/alerts/read-all",
        Some(&token),
    )
    .await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// ── list_favorite_ids (GET /ids) — OptionalRequestPrincipal ──────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_favorite_ids_anonymous_returns_2xx(pool: PgPool) {
    let app = favorites_router(pool);
    let status = send(&app, Method::GET, "/api/v1/favorites/ids", None).await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_favorite_ids_authenticated_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "ids").await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send(&app, Method::GET, "/api/v1/favorites/ids", Some(&token)).await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// ── get_favorite_listing_ids — read-amplification fix regression ─────────────
//
// `GET /api/v1/favorites/ids` must project ONLY the listing IDs, without the
// full-listing JOIN + per-favorite correlated photo subquery that
// `get_favorites_with_listings` runs (read-amplification / N+1). The dedicated
// `get_favorite_listing_ids` query must return the identical ID *set and order*
// the full fetch would: newest-first, and with the `status <> 'draft'`
// visibility filter preserved. This test pins that contract so the fix can't
// regress into either the slow path or a naive
// `SELECT listing_id FROM portal_favorites` (which would leak draft IDs).

async fn seed_listing_with_status(pool: &PgPool, tag: &str, owner: Uuid, status: &str) -> Uuid {
    let org = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO organizations (name, slug, contact_email, status)
        VALUES ($1, $2, $3, 'active')
        RETURNING id
        "#,
    )
    .bind(format!("Fav Org {tag}"))
    .bind(format!("fav-org-{tag}"))
    .bind(format!("{tag}@fav-org.test"))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_org({tag}): {e}"));

    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listings
            (organization_id, created_by, status, transaction_type,
             title, property_type, price, currency,
             street, city, postal_code, country)
        VALUES ($1, $2, $3, 'sale',
                'Fav Listing', 'apartment', 120000.00, 'EUR',
                'Test Street 9', 'Bratislava', '81101', 'SK')
        RETURNING id
        "#,
    )
    .bind(org)
    .bind(owner)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_listing({tag}): {e}"))
}

async fn seed_favorite_at(pool: &PgPool, user_id: Uuid, listing_id: Uuid, created_at: &str) {
    sqlx::query(
        "INSERT INTO portal_favorites (user_id, listing_id, created_at) \
         VALUES ($1, $2, $3::timestamptz)",
    )
    .bind(user_id)
    .bind(listing_id)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("seed_favorite_at failed");
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn favorite_listing_ids_are_newest_first_and_exclude_drafts(pool: PgPool) {
    let user = seed_user(&pool, "ids-lean").await;

    // Two active listings favorited at distinct times, plus one draft listing
    // that is also favorited (the draft must NOT surface in the IDs).
    let older = seed_listing_with_status(&pool, "ids-older", user, "active").await;
    let newer = seed_listing_with_status(&pool, "ids-newer", user, "active").await;
    let draft = seed_listing_with_status(&pool, "ids-draft", user, "draft").await;

    seed_favorite_at(&pool, user, older, "2026-01-01T00:00:00Z").await;
    seed_favorite_at(&pool, user, newer, "2026-02-01T00:00:00Z").await;
    seed_favorite_at(&pool, user, draft, "2026-03-01T00:00:00Z").await;

    let repo = RealityPortalRepository::new(pool.clone());

    let ids = repo
        .get_favorite_listing_ids(user)
        .await
        .expect("get_favorite_listing_ids");

    // Newest-first, draft excluded — exactly the IDs the full fetch would yield.
    assert_eq!(
        ids,
        vec![newer, older],
        "expected newest-first non-draft IDs [newer, older], got {ids:?}"
    );

    // Cross-check: the lean projection matches the full fetch's ID set/order.
    let full = repo
        .get_favorites_with_listings(user)
        .await
        .expect("get_favorites_with_listings");
    let full_ids: Vec<Uuid> = full.into_iter().map(|f| f.listing_id).collect();
    assert_eq!(
        ids, full_ids,
        "lean ID projection diverged from the full fetch"
    );
}

// ── check_favorite (GET /{listing_id}/check) ─────────────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn check_favorite_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "check").await;
    let token = mint_token(user);
    let listing_id = Uuid::new_v4();
    let app = favorites_router(pool);
    let status = send(
        &app,
        Method::GET,
        &format!("/api/v1/favorites/{listing_id}/check"),
        Some(&token),
    )
    .await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// ── add_favorite (POST /{listing_id}) ────────────────────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn add_favorite_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "add").await;
    let listing_id = seed_listing(&pool, "add", user).await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/favorites/{listing_id}"),
        Some(&token),
        json!({}),
    )
    .await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// Regression: the utoipa contract documents `201 Created` for this
// resource-creation POST; the handler must agree (it previously returned 200).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn add_favorite_returns_201(pool: PgPool) {
    let user = seed_user(&pool, "add-201").await;
    let listing_id = seed_listing(&pool, "add-201", user).await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/favorites/{listing_id}"),
        Some(&token),
        json!({}),
    )
    .await;
    assert_eq!(status, 201, "add_favorite must return 201 Created");
}

// ── remove_favorite (DELETE /{listing_id}) ───────────────────────────────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn remove_favorite_returns_2xx(pool: PgPool) {
    let user = seed_user(&pool, "remove").await;
    let listing_id = seed_listing(&pool, "remove", user).await;
    seed_favorite(&pool, user, listing_id).await;
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/favorites/{listing_id}"),
        Some(&token),
    )
    .await;
    assert!(status.is_success(), "expected 2xx, got {status}");
}

// ── GH #1300 regression: public portal user without org membership ──────────

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn public_portal_user_without_membership_can_list_favorites(pool: PgPool) {
    let user = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ('buyer@favorites-hp.test', 'hash', 'Buyer', 'active', NOW(), 'public')
        RETURNING id
        "#,
    )
    .fetch_one(&pool)
    .await
    .expect("seed public user");
    let token = mint_token(user);
    let app = favorites_router(pool);
    let status = send(&app, Method::GET, "/api/v1/favorites", Some(&token)).await;
    assert!(
        status.is_success(),
        "a public portal user must reach their own favorites, got {status}"
    );
}

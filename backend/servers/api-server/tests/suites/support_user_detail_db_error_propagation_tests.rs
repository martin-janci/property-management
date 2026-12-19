//! Regression (#4194): the platform-admin support user-detail handler
//! (`get_user_for_support`, `GET /api/v1/platform-admin/support/users/{id}`)
//! must propagate a repository/DB error as `500 DATABASE_ERROR`, not coerce it
//! to an empty result.
//!
//! Before #4194 the handler fetched the user's org memberships and active
//! sessions with `.unwrap_or_default()`, silently mapping any `sqlx::Error`
//! (timeout, pool exhaustion, a broken relation) to an *empty* `Vec`. On this
//! security-relevant support surface a transient DB failure therefore rendered
//! the user as having NO memberships and NO active sessions — an operator
//! deciding whether to revoke a compromised user's sessions or audit their org
//! access would wrongly conclude there was nothing to act on. #4194 replaced
//! both `.unwrap_or_default()` calls with `.map_err(..)?` → `500`.
//!
//! Fault-injection pattern (mirrors the worker-supervision regression template:
//! exercise the real code path and force the failure the fix guards against):
//! the user row is seeded so the *first*, always-propagated `users` lookup
//! succeeds, then the specific relation that ONLY the memberships query
//! (`organization_members`) or the sessions query (`refresh_tokens.user_agent`)
//! reads is broken, so exactly that downstream query returns `Err`.
//!
//! On the pre-#4194 code each test fails: the swallowed error yields `200 OK`
//! with an empty list instead of the expected `500`.

#![allow(dead_code)]

use api_server::services::JwtService;
use axum::http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::TestApp;

const TEST_JWT_SECRET: &str =
    "test-secret-key-that-is-at-least-64-characters-long-for-testing-purposes";

/// Seed a platform-principal user (gates on `users.principal_kind`) and return
/// its id.
async fn seed_platform_user(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ($1, 'h', 'Support DB-Error Test', 'active', NOW(), 'platform')
        RETURNING id
        "#,
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .expect("seed platform user")
}

/// Seed an ordinary target user to be looked up by the support handler.
async fn seed_target_user(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ($1, 'h', 'Target User', 'active', NOW(), 'public')
        RETURNING id
        "#,
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .expect("seed target user")
}

/// Mark the user MFA-enrolled (the capability gate's step-2.5 wall).
async fn enroll_mfa(pool: &PgPool, user_id: Uuid) {
    sqlx::query(
        r#"
        INSERT INTO user_2fa (user_id, secret, enabled, enabled_at, backup_codes, backup_codes_remaining)
        VALUES ($1, 'unused-secret', true, NOW(), '[]'::jsonb, 0)
        ON CONFLICT (user_id) DO UPDATE SET enabled = true, enabled_at = NOW()
        "#,
    )
    .bind(user_id)
    .execute(pool)
    .await
    .expect("enroll mfa");
}

/// Grant a single `mfa_required = false` capability so the extractor's MFA
/// recency check is skipped. `granted_by` must be a distinct real user.
async fn grant_capability(pool: &PgPool, user_id: Uuid, granted_by: Uuid, capability: &str) {
    sqlx::query(
        r#"
        INSERT INTO capability_grants
            (user_id, capability, granted_by, expires_at, mfa_required, note)
        VALUES ($1, $2, $3, NULL, false, 'support-db-error-propagation-test')
        "#,
    )
    .bind(user_id)
    .bind(capability)
    .bind(granted_by)
    .execute(pool)
    .await
    .expect("grant capability");
}

/// Mint a platform-kind bearer JWT validated by `TestApp`'s JWT secret. The
/// handler's `extract_super_admin_token` trusts the signed `kind` claim.
fn mint_platform_token(user_id: Uuid, email: &str) -> String {
    let svc = JwtService::new(TEST_JWT_SECRET).expect("jwt service");
    svc.generate_access_token_with_kind(
        user_id,
        email,
        "Support DB-Error Test",
        None,
        Some(vec!["super_admin".to_string()]),
        Some("platform".to_string()),
    )
    .expect("mint token")
}

/// Provision a fully-authorized platform admin holding `Capability::UsersRead`
/// (serialized `"users_read"`) — the capability guarding the support route.
async fn authorized_admin_token(pool: &PgPool, label: &str) -> String {
    let email = format!("support-admin-{label}-{}@test.local", Uuid::new_v4());
    let granter_email = format!("support-granter-{label}-{}@test.local", Uuid::new_v4());
    let admin = seed_platform_user(pool, &email).await;
    let granter = seed_platform_user(pool, &granter_email).await;
    enroll_mfa(pool, admin).await;
    grant_capability(pool, admin, granter, "users_read").await;
    mint_platform_token(admin, &email)
}

fn support_user_uri(target: Uuid) -> String {
    format!("/api/v1/platform-admin/support/users/{target}")
}

/// A DB error raised by the *memberships* query must surface as `500`, not a
/// silently-empty membership list. Fails on pre-#4194 (`.unwrap_or_default()`
/// → `200`).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn support_user_detail_propagates_db_error_from_memberships(pool: PgPool) {
    let app = TestApp::new(pool.clone()).await;
    let token = authorized_admin_token(&pool, "memberships").await;
    let target = seed_target_user(&pool, &format!("target-{}@test.local", Uuid::new_v4())).await;

    // Fault injection: break ONLY the memberships query. The user lookup
    // (`users`) still succeeds, so the handler reaches the previously-swallowed
    // `get_user_memberships` call, whose `FROM organization_members` now errors.
    sqlx::query("DROP TABLE organization_members CASCADE")
        .execute(&pool)
        .await
        .expect("drop organization_members");

    let resp = app
        .get(&support_user_uri(target))
        .bearer(&token)
        .send()
        .await;

    assert_eq!(
        resp.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "a DB error from the memberships query must be propagated as 500, not \
         swallowed into an empty list; got {} — body: {}",
        resp.status,
        resp.text()
    );
    assert_eq!(
        resp.json_value()["code"],
        serde_json::json!("DATABASE_ERROR"),
        "body: {}",
        resp.text()
    );
}

/// A DB error raised by the *sessions* query must surface as `500`, not a
/// silently-empty session list. Fails on pre-#4194 (`.unwrap_or_default()`
/// → `200`).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn support_user_detail_propagates_db_error_from_sessions(pool: PgPool) {
    let app = TestApp::new(pool.clone()).await;
    let token = authorized_admin_token(&pool, "sessions").await;
    let target = seed_target_user(&pool, &format!("target-{}@test.local", Uuid::new_v4())).await;

    // Fault injection scoped to the sessions query: `get_user_sessions` selects
    // `user_agent` from `refresh_tokens`; dropping just that column makes that
    // query (and only it) error, while leaving `refresh_tokens` usable by any
    // auth/session middleware and leaving the memberships query intact.
    sqlx::query("ALTER TABLE refresh_tokens DROP COLUMN user_agent")
        .execute(&pool)
        .await
        .expect("drop refresh_tokens.user_agent");

    let resp = app
        .get(&support_user_uri(target))
        .bearer(&token)
        .send()
        .await;

    assert_eq!(
        resp.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "a DB error from the sessions query must be propagated as 500, not \
         swallowed into an empty list; got {} — body: {}",
        resp.status,
        resp.text()
    );
    assert_eq!(
        resp.json_value()["code"],
        serde_json::json!("DATABASE_ERROR"),
        "body: {}",
        resp.text()
    );
}

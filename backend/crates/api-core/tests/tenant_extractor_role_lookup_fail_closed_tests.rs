//! Regression: `TenantExtractor` must FAIL CLOSED when the role-resolution
//! DB lookup *errors*.
//!
//! # The fail-open vector
//!
//! The production login flow mints access tokens without a `role` claim (the
//! org is chosen per request via Host / `X-Tenant-ID`), so when `auth_user.role`
//! is `None` the extractor reads the caller's active role from
//! `organization_members` (see `extractors/tenant.rs`). That lookup has three
//! outcomes:
//!
//!   * `Ok(Some(role))` — a membership row exists → use it.
//!   * `Ok(None)` — authenticated non-member → `Guest` (most restrictive; this
//!     is the intended, by-design permissive behavior of the non-validated
//!     extractor, issue #2107).
//!   * `Err(e)` — the lookup itself FAILED (DB down, pool exhausted, transient
//!     error). The role is *unknown*.
//!
//! The `Err(e)` arm previously swallowed the error and defaulted to
//! `TenantRole::Guest`, then ADMITTED the request. That is a fail-open: an
//! errored authorization lookup resolves to an identity (`Guest`, level 10)
//! that satisfies `require_authenticated` (`min_level 1`) and every guard at or
//! below its level, so an infrastructure failure silently cleared the auth gate.
//!
//! The sibling `ValidatedTenantExtractor` already fails closed on the identical
//! `get_user_role_type` error (returns `500`). This test pins `TenantExtractor`
//! to the same fail-closed contract: an errored role lookup must DENY (`500`),
//! never fabricate a `Guest` identity and admit.

use api_core::extractors::tenant::{TenantExtractor, TenantMembershipProvider};
use axum::extract::FromRequestParts;
use axum::http::{Request, StatusCode};
use common::TenantRole;
use db::DbPool;
use jsonwebtoken::{encode, EncodingKey, Header};
use serde::Serialize;
use uuid::Uuid;

const SECRET: &str = "test-secret-min-32-chars-for-jwt-signing-okay";

/// State satisfying `TenantMembershipProvider` with a `connect_lazy` pool
/// pointed at an unreachable address. The JWT decode succeeds (no DB), but the
/// subsequent `get_user_role_type` query cannot connect and returns `Err` —
/// exactly the "role lookup errors" condition under test.
#[derive(Clone)]
struct DeadPoolState {
    pool: DbPool,
}

impl DeadPoolState {
    fn new() -> Self {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy("postgres://never-used:never@127.0.0.1:1/never")
            .expect("lazy pool init");
        Self { pool }
    }
}

impl TenantMembershipProvider for DeadPoolState {
    fn db_pool(&self) -> &DbPool {
        &self.pool
    }
}

/// Mirrors `api_core::extractors::auth::Claims` on the wire. `role` is typed as
/// the real `Option<TenantRole>` so it serializes byte-identically to what the
/// extractor deserializes.
#[derive(Serialize)]
struct MintClaims {
    sub: Uuid,
    exp: i64,
    iat: i64,
    token_type: String,
    tenant_id: Option<Uuid>,
    role: Option<TenantRole>,
    email: String,
    name: String,
}

fn mint_token(role: Option<TenantRole>) -> String {
    let now = chrono::Utc::now().timestamp();
    let claims = MintClaims {
        sub: Uuid::new_v4(),
        iat: now,
        exp: now + 3600,
        token_type: "access".to_string(),
        tenant_id: None,
        role,
        email: "tester@example.com".to_string(),
        name: "Tester".to_string(),
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()),
    )
    .expect("mint test JWT")
}

fn parts_for(req: Request<()>) -> axum::http::request::Parts {
    let (parts, _) = req.into_parts();
    parts
}

/// Regression (fail-open → fail-closed): a valid, role-less access token whose
/// role lookup ERRORS must be denied with `500`, NOT admitted as `Guest`.
#[tokio::test]
async fn role_lookup_db_error_fails_closed_not_guest() {
    std::env::set_var("JWT_SECRET", SECRET);
    let state = DeadPoolState::new();
    let token = mint_token(None); // no role claim → extractor hits the DB lookup
    let tenant_id = Uuid::new_v4();

    let mut parts = parts_for(
        Request::builder()
            .uri("/anything")
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Tenant-ID", tenant_id.to_string())
            .body(())
            .expect("build req"),
    );

    let result = TenantExtractor::from_request_parts(&mut parts, &state).await;

    match result {
        Ok(TenantExtractor(ctx)) => panic!(
            "FAIL-OPEN: the role-resolution DB error was swallowed into role={:?} \
             and the request was ADMITTED. An errored authorization lookup must \
             fail CLOSED (deny), never fabricate a Guest identity and admit — \
             that is the vector this test guards.",
            ctx.role
        ),
        Err((status, _msg)) => assert_eq!(
            status,
            StatusCode::INTERNAL_SERVER_ERROR,
            "an errored role lookup must fail closed with 500, matching \
             ValidatedTenantExtractor's behavior on the same lookup error"
        ),
    }
}

/// Guard against over-reach: the fix touches ONLY the lookup-error arm. A token
/// that CARRIES a role claim never performs the DB lookup, so it still resolves
/// to that exact role even against a dead pool (role is read from the JWT).
#[tokio::test]
async fn role_from_jwt_claim_bypasses_db_and_is_preserved() {
    std::env::set_var("JWT_SECRET", SECRET);
    let state = DeadPoolState::new();
    let token = mint_token(Some(TenantRole::Manager));
    let tenant_id = Uuid::new_v4();

    let mut parts = parts_for(
        Request::builder()
            .uri("/anything")
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Tenant-ID", tenant_id.to_string())
            .body(())
            .expect("build req"),
    );

    let TenantExtractor(ctx) = TenantExtractor::from_request_parts(&mut parts, &state)
        .await
        .expect("a token carrying a role claim must resolve without any DB lookup");
    assert_eq!(
        ctx.role,
        TenantRole::Manager,
        "a role present in the JWT claim must be used verbatim (no DB lookup, \
         no fail-closed denial) — the fix must not regress this path"
    );
}

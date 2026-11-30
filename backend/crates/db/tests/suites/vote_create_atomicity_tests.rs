//! Regression for the non-atomic vote-create finding
//! (`code-review-ppt-web-ui-vote-create-non-atomic-orphan`).
//!
//! `VoteRepository::create_vote` (and `create`) write two rows when a vote is
//! created: the `votes` row, then a `vote_audit_log` entry. Before the fix
//! those two statements ran on the shared pool with no enclosing transaction,
//! so a failure writing the audit entry left the already-committed `votes` row
//! behind — an orphaned vote with no corresponding audit trail.
//!
//! This test forces the audit insert to fail (a `CHECK (false)` constraint on
//! `vote_audit_log`, which only rejects new inserts) and asserts that the vote
//! row is *not* left behind. With the two writes wrapped in one transaction,
//! the whole operation rolls back on partial failure and no orphan survives.
//!
//! `#[sqlx::test]` gives each test its own freshly-migrated database, so the
//! schema mutation here is local to this test and never leaks to siblings.

use db::models::CreateVote;
use db::repositories::VoteRepository;
use sqlx::PgPool;
use uuid::Uuid;

async fn super_admin_ctx(pool: &PgPool) {
    sqlx::query("SELECT set_request_context(NULL, NULL, TRUE)")
        .execute(pool)
        .await
        .expect("set_request_context super-admin");
}

/// Seed a minimal org + user + building and return `(org, building, user)`.
async fn seed(pool: &PgPool, slug: &str) -> (Uuid, Uuid, Uuid) {
    let org: Uuid = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug, contact_email, status) \
         VALUES ($1, $1, $2, 'active') RETURNING id",
    )
    .bind(slug)
    .bind(format!("{slug}@vote-atomic.test"))
    .fetch_one(pool)
    .await
    .expect("seed org");

    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (email, password_hash, name, status, email_verified_at) \
         VALUES ($1, 'h', 'Owner', 'active', NOW()) RETURNING id",
    )
    .bind(format!("{slug}-owner@vote-atomic.test"))
    .fetch_one(pool)
    .await
    .expect("seed user");

    let building: Uuid = sqlx::query_scalar(
        "INSERT INTO buildings (organization_id, name, street, city, postal_code, country) \
         VALUES ($1, 'B', 'S', 'C', '00000', 'SK') RETURNING id",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .expect("seed building");

    (org, building, user)
}

#[sqlx::test(migrations = "./migrations")]
async fn create_vote_rolls_back_vote_when_audit_insert_fails(pool: PgPool) {
    super_admin_ctx(&pool).await;
    let (org, building, user) = seed(&pool, "vote-atomic").await;
    let repo = VoteRepository::new(pool.clone());

    // Force the second write (the `vote_audit_log` insert) to fail. The table
    // is empty, so adding the constraint succeeds; every subsequent insert
    // violates it. This reproduces a partial failure mid-create.
    sqlx::query("ALTER TABLE vote_audit_log ADD CONSTRAINT force_audit_fail CHECK (false)")
        .execute(&pool)
        .await
        .expect("install forced-failure constraint");

    let title = "atomicity-probe-vote".to_string();
    let result = repo
        .create_vote(CreateVote {
            organization_id: org,
            building_id: building,
            title: title.clone(),
            description: None,
            start_at: None,
            end_at: chrono::Utc::now() + chrono::Duration::days(7),
            quorum_type: db::models::vote::quorum_type::SIMPLE_MAJORITY.to_string(),
            quorum_percentage: Some(50),
            allow_delegation: Some(false),
            anonymous_voting: Some(false),
            created_by: user,
        })
        .await;

    // The audit insert must fail, so the whole call fails.
    assert!(
        result.is_err(),
        "create_vote should fail when the audit insert is rejected"
    );

    // ...and, crucially, must not leave an orphaned vote row behind.
    let orphans: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM votes WHERE title = $1")
        .bind(&title)
        .fetch_one(&pool)
        .await
        .expect("count votes");

    assert_eq!(
        orphans, 0,
        "vote row must be rolled back when the audit insert fails (no orphan)"
    );
}

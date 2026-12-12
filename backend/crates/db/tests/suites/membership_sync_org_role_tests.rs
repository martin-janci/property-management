//! Regression tests for `MembershipRepository::sync_org_role` — back-fill of
//! PR #3985 fix #6 (`docs/validation/fix-to-test-map-pr-3985.md`, P1 item 6):
//! "Demoting/removing a member revokes matching `user_memberships` manager
//! grants."
//!
//! Why this is a distinct gap
//! --------------------------
//! The pre-existing `membership_revocation_tests.rs` exercises the low-level
//! `grant()` / `revoke()` / `is_active()` primitives. The actual #3985 fix is
//! higher up: the org-members demote/remove flow calls `sync_org_role`, which
//! must bring `user_memberships` in line with the new `organization_members`
//! state so a demoted or removed member cannot keep a stale **manager** grant.
//! `sync_org_role` had no test — this file is that back-fill.
//!
//! Privilege retention (a demoted manager who silently keeps `is_manager_in_org
//! == true`) is a classic silent re-regression: the authz gates
//! (`is_active` / `is_manager_in_org`) read only `user_memberships`, so the
//! property under test is exactly "the grant row is gone after demote/remove".

use crate::common::seed_org;
use db::models::membership::GrantMembership;
use db::repositories::MembershipRepository;
use sqlx::PgPool;
use uuid::Uuid;

async fn seed_user(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at)
        VALUES ($1, 'test_hash', 'Sync User', 'active', NOW())
        RETURNING id
        "#,
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .expect("seed user")
}

/// Demote a manager to a plain member: the `manager` grant must be revoked and
/// the member must no longer pass the manager-tier gate, while remaining an
/// active member of the org.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn demote_manager_to_member_revokes_manager_grant(pool: PgPool) {
    let org = seed_org(&pool, "sync-demote-1").await;
    let user = seed_user(&pool, "demote1@sync.test").await;
    let repo = MembershipRepository::new(pool.clone());

    repo.grant(GrantMembership {
        user_id: user,
        organization_id: org,
        role: "manager".into(),
        granted_by: None,
        expires_at: None,
    })
    .await
    .expect("grant manager");

    assert!(
        repo.is_manager_in_org(user, org)
            .await
            .expect("is_manager pre"),
        "freshly-granted manager must pass the manager gate"
    );

    // Demote: organization_members now says 'member'.
    repo.sync_org_role(user, org, Some("member"), None)
        .await
        .expect("sync to member");

    assert!(
        !repo
            .is_manager_in_org(user, org)
            .await
            .expect("is_manager post"),
        "demoted member must lose the manager-tier grant (defends fix #6)"
    );
    assert!(
        repo.is_active(user, org).await.expect("is_active post"),
        "demoted user is still an active member of the org"
    );

    // Exactly one active row remains, and it is the 'member' role.
    let rows = repo.list_for_user(user).await.expect("list_for_user");
    let active_roles: Vec<String> = rows
        .into_iter()
        .filter(|r| r.organization_id == org)
        .map(|r| r.role)
        .collect();
    assert_eq!(
        active_roles,
        vec!["member".to_string()],
        "only the member grant should remain active after demote"
    );
}

/// Removing a member (`new_role = None`) revokes every active grant, including a
/// manager grant, so the user fails both the active-membership and manager
/// gates.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn remove_member_revokes_all_grants(pool: PgPool) {
    let org = seed_org(&pool, "sync-remove-1").await;
    let user = seed_user(&pool, "remove1@sync.test").await;
    let repo = MembershipRepository::new(pool.clone());

    repo.grant(GrantMembership {
        user_id: user,
        organization_id: org,
        role: "org_admin".into(),
        granted_by: None,
        expires_at: None,
    })
    .await
    .expect("grant org_admin");
    assert!(repo.is_active(user, org).await.expect("active pre"));
    assert!(repo
        .is_manager_in_org(user, org)
        .await
        .expect("manager pre"));

    // Remove from org.
    repo.sync_org_role(user, org, None, None)
        .await
        .expect("sync remove");

    assert!(
        !repo.is_active(user, org).await.expect("active post"),
        "removed member must have no active membership"
    );
    assert!(
        !repo
            .is_manager_in_org(user, org)
            .await
            .expect("manager post"),
        "removed member must not retain a manager grant"
    );
    let remaining: Vec<_> = repo
        .list_for_user(user)
        .await
        .expect("list_for_user")
        .into_iter()
        .filter(|r| r.organization_id == org)
        .collect();
    assert!(remaining.is_empty(), "no active rows after removal");
}

/// A demote in one org must not touch the user's grants in another org.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn sync_in_one_org_does_not_affect_another(pool: PgPool) {
    let org_a = seed_org(&pool, "sync-iso-a").await;
    let org_b = seed_org(&pool, "sync-iso-b").await;
    let user = seed_user(&pool, "iso@sync.test").await;
    let repo = MembershipRepository::new(pool.clone());

    for org in [org_a, org_b] {
        repo.grant(GrantMembership {
            user_id: user,
            organization_id: org,
            role: "manager".into(),
            granted_by: None,
            expires_at: None,
        })
        .await
        .expect("grant manager");
    }

    // Remove from org A only.
    repo.sync_org_role(user, org_a, None, None)
        .await
        .expect("remove from A");

    assert!(!repo.is_active(user, org_a).await.expect("A inactive"));
    assert!(
        repo.is_manager_in_org(user, org_b)
            .await
            .expect("B manager"),
        "org B's manager grant must be untouched by an org A removal"
    );
}

/// Re-promoting a previously-demoted user re-arms the manager grant (the
/// `ON CONFLICT DO UPDATE` re-grant path), proving the revoke is a state change
/// rather than a tombstone that blocks future grants.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn re_promote_after_demote_restores_manager(pool: PgPool) {
    let org = seed_org(&pool, "sync-repromote").await;
    let user = seed_user(&pool, "repromote@sync.test").await;
    let repo = MembershipRepository::new(pool.clone());

    repo.grant(GrantMembership {
        user_id: user,
        organization_id: org,
        role: "manager".into(),
        granted_by: None,
        expires_at: None,
    })
    .await
    .expect("grant manager");

    repo.sync_org_role(user, org, Some("member"), None)
        .await
        .expect("demote");
    assert!(!repo
        .is_manager_in_org(user, org)
        .await
        .expect("not manager"));

    repo.sync_org_role(user, org, Some("manager"), None)
        .await
        .expect("re-promote");
    assert!(
        repo.is_manager_in_org(user, org)
            .await
            .expect("manager again"),
        "re-promotion must restore the manager grant"
    );
}

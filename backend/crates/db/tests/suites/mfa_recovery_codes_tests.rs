//! Per-row MFA recovery codes (`mfa_recovery_codes`, migration 00149).
//!
//! Regeneration must revoke the codes issued at enrollment, and a code must
//! work exactly once.

use db::repositories::TwoFactorAuthRepository;
use sqlx::PgPool;
use uuid::Uuid;

async fn seed_user_with_2fa(pool: &PgPool) -> Uuid {
    let user: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ($1, 'test_hash', 'MFA User', 'active', NOW(), 'public')
        RETURNING id
        "#,
    )
    .bind(format!("mfa-{}@example.test", Uuid::new_v4()))
    .fetch_one(pool)
    .await
    .expect("seed user");
    sqlx::query(
        r#"
        INSERT INTO user_2fa (user_id, secret, backup_codes, backup_codes_remaining)
        VALUES ($1, 'JBSWY3DPEHPK3PXP', '["legacy-hash"]'::jsonb, 1)
        "#,
    )
    .bind(user)
    .execute(pool)
    .await
    .expect("seed user_2fa");
    user
}

async fn remaining(pool: &PgPool, user: Uuid) -> i32 {
    sqlx::query_scalar("SELECT backup_codes_remaining FROM user_2fa WHERE user_id = $1")
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn regenerate_replaces_enrollment_codes(pool: PgPool) {
    let user = seed_user_with_2fa(&pool).await;
    sqlx::query("INSERT INTO mfa_recovery_codes (user_id, code_hash) VALUES ($1, 'old-1')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let repo = TwoFactorAuthRepository::new(pool.clone());

    let mut conn = pool.acquire().await.unwrap();
    repo.replace_recovery_codes_rls(&mut conn, user, &["new-1".into(), "new-2".into()])
        .await
        .unwrap();

    let mut hashes: Vec<String> = repo
        .list_unused_recovery_codes(user)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, h)| h)
        .collect();
    hashes.sort();
    assert_eq!(hashes, vec!["new-1".to_string(), "new-2".to_string()]);

    assert_eq!(remaining(&pool, user).await, 2);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn recovery_code_is_consumed_once(pool: PgPool) {
    let user = seed_user_with_2fa(&pool).await;
    let repo = TwoFactorAuthRepository::new(pool.clone());
    let mut conn = pool.acquire().await.unwrap();
    repo.replace_recovery_codes_rls(&mut conn, user, &["only".into()])
        .await
        .unwrap();
    let (id, _) = repo.list_unused_recovery_codes(user).await.unwrap()[0].clone();

    assert!(repo.consume_recovery_code(user, id).await.unwrap());
    assert!(!repo.consume_recovery_code(user, id).await.unwrap());
    assert!(repo
        .list_unused_recovery_codes(user)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(remaining(&pool, user).await, 0);
}

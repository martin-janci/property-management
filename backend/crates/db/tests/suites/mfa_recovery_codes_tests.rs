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
        .list_unused_recovery_codes_for_login(user)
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
    let (id, _) = repo
        .list_unused_recovery_codes_for_login(user)
        .await
        .unwrap()[0]
        .clone();

    assert!(repo
        .consume_recovery_code_for_login(user, id)
        .await
        .unwrap());
    assert!(!repo
        .consume_recovery_code_for_login(user, id)
        .await
        .unwrap());
    assert!(repo
        .list_unused_recovery_codes_for_login(user)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(remaining(&pool, user).await, 0);
}

/// Rotation as a non-owner role under RLS: migration 00149 has no DELETE
/// policy on `mfa_recovery_codes`, so retiring the old codes must not rely on
/// DELETE (which would silently match nothing and leave them valid).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn rotation_under_rls_retires_old_codes(pool: PgPool) {
    let user = seed_user_with_2fa(&pool).await;
    sqlx::query("INSERT INTO mfa_recovery_codes (user_id, code_hash) VALUES ($1, 'old-1')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();

    let role = format!("ppt_rls_test_{}", Uuid::new_v4().simple());
    for stmt in [
        format!("CREATE ROLE \"{role}\" NOSUPERUSER NOBYPASSRLS"),
        format!(
            "GRANT SELECT, INSERT, UPDATE, DELETE ON mfa_recovery_codes, user_2fa TO \"{role}\""
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(stmt))
            .execute(&pool)
            .await
            .unwrap();
    }

    let repo = TwoFactorAuthRepository::new(pool.clone());
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("SELECT set_config('app.current_user_id', $1, false)")
        .bind(user.to_string())
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("SET ROLE \"{role}\"")))
        .execute(&mut *conn)
        .await
        .unwrap();
    repo.replace_recovery_codes_rls(&mut conn, user, &["new-1".into()])
        .await
        .unwrap();
    sqlx::query("RESET ROLE").execute(&mut *conn).await.unwrap();
    drop(conn);

    let hashes: Vec<String> = repo
        .list_unused_recovery_codes_for_login(user)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, h)| h)
        .collect();
    assert_eq!(hashes, vec!["new-1".to_string()]);
}

/// Two rotations at once must leave exactly one batch valid.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn concurrent_rotations_leave_one_batch(pool: PgPool) {
    let user = seed_user_with_2fa(&pool).await;
    let repo = TwoFactorAuthRepository::new(pool.clone());
    let batch_a: Vec<String> = (0..10).map(|i| format!("a-{i}")).collect();
    let batch_b: Vec<String> = (0..10).map(|i| format!("b-{i}")).collect();

    for _ in 0..5 {
        let mut c1 = pool.acquire().await.unwrap();
        let mut c2 = pool.acquire().await.unwrap();
        let (r1, r2) = tokio::join!(
            repo.replace_recovery_codes_rls(&mut c1, user, &batch_a),
            repo.replace_recovery_codes_rls(&mut c2, user, &batch_b),
        );
        r1.unwrap();
        r2.unwrap();

        let unused = repo
            .list_unused_recovery_codes_for_login(user)
            .await
            .unwrap();
        assert_eq!(unused.len(), 10, "both batches stayed valid");
        let prefix = &unused[0].1[..2];
        assert!(unused.iter().all(|(_, h)| h.starts_with(prefix)));
        assert_eq!(remaining(&pool, user).await, 10);
    }
}

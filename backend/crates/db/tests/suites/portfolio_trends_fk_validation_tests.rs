//! Migration 00263 — VALIDATE the `NOT VALID` catalog FK on
//! `portfolio_trends.metric_name`.
//!
//! 00255 tied `portfolio_trends.metric_name` to `portfolio_metric_catalog` via
//! `portfolio_trends_metric_name_fkey`, added `NOT VALID`: the constraint
//! enforces every new insert/update (the catalog is the source of truth) but
//! Postgres never scanned the pre-existing rows, so in long-lived databases the
//! constraint sat `convalidated = false` and legacy free-form `metric_name`
//! values recorded before the catalog existed could still violate it. 00263
//! registers any orphan `metric_name` values still present in `portfolio_trends`
//! into the catalog (inactive, non-destructive) and then runs
//! `VALIDATE CONSTRAINT`, flipping the FK to validated. These tests pin that
//! end state.

use sqlx::PgPool;

use crate::common::{seed_org, set_ctx};

/// After all migrations, the catalog FK must be VALIDATED (`convalidated = true`),
/// not merely present-but-`NOT VALID`. Fails before 00263: 00255 leaves the
/// constraint `NOT VALID`, so nothing flips `convalidated` to true.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn metric_name_catalog_fk_is_validated(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;

    let convalidated: bool = sqlx::query_scalar(
        "SELECT convalidated FROM pg_constraint \
         WHERE conname = 'portfolio_trends_metric_name_fkey'",
    )
    .fetch_one(&pool)
    .await
    .expect("the portfolio_trends -> portfolio_metric_catalog FK must exist");

    assert!(
        convalidated,
        "portfolio_trends_metric_name_fkey must be VALIDATED after migration 00263, \
         not left NOT VALID from 00255"
    );
}

/// Legacy orphan `metric_name` values (recorded before the catalog existed)
/// must be auto-registered as inactive catalog placeholders by 00263 so the FK
/// validates without deleting history. Simulates the pre-00263 state by
/// dropping the (now-validated) FK, inserting an orphan trend row, re-adding
/// the `NOT VALID` constraint exactly as 00255 did, then re-applying 00263
/// (idempotent) — the same re-apply pattern as `portfolio_trends_schema_tests`.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn orphan_metric_name_is_registered_then_fk_validates(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-fk-validate").await;

    // Return to the pre-00263 world: drop the validated FK so a row whose
    // metric_name is absent from the catalog can be inserted.
    sqlx::raw_sql("ALTER TABLE portfolio_trends DROP CONSTRAINT portfolio_trends_metric_name_fkey")
        .execute(&pool)
        .await
        .expect("drop validated FK");

    sqlx::query(
        "INSERT INTO portfolio_trends \
             (organization_id, metric_name, recorded_at, value, period_type) \
         VALUES ($1, 'legacy_freeform_metric', DATE '2026-01-31', 42, 'monthly')",
    )
    .bind(org)
    .execute(&pool)
    .await
    .expect("insert legacy orphan trend row");

    // Re-add the soft FK exactly as 00255 did: enforced for new writes, NOT
    // VALID against the orphan row just inserted.
    sqlx::raw_sql(
        "ALTER TABLE portfolio_trends \
             ADD CONSTRAINT portfolio_trends_metric_name_fkey \
             FOREIGN KEY (metric_name) \
             REFERENCES portfolio_metric_catalog(metric_name) \
             ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID",
    )
    .execute(&pool)
    .await
    .expect("re-add NOT VALID FK");

    // Precondition: the FK is NOT VALID and the orphan is absent from the catalog.
    let before: bool = sqlx::query_scalar(
        "SELECT convalidated FROM pg_constraint \
         WHERE conname = 'portfolio_trends_metric_name_fkey'",
    )
    .fetch_one(&pool)
    .await
    .expect("read convalidated");
    assert!(
        !before,
        "precondition: FK must be NOT VALID before 00263 re-apply"
    );

    // Re-apply 00263 over the orphan row.
    sqlx::raw_sql(include_str!(
        "../../migrations/00263_validate_portfolio_trends_metric_name_fk.sql"
    ))
    .execute(&pool)
    .await
    .expect("re-apply 00263");

    // The orphan metric_name is now a catalog entry — inactive and uncategorised.
    let (is_active, category): (bool, Option<String>) = sqlx::query_as(
        "SELECT is_active, category::text FROM portfolio_metric_catalog \
         WHERE metric_name = 'legacy_freeform_metric'",
    )
    .fetch_one(&pool)
    .await
    .expect("orphan metric_name must be auto-registered in the catalog");
    assert!(!is_active, "auto-registered orphan must be inactive");
    assert!(
        category.is_none(),
        "auto-registered orphan must be uncategorised"
    );

    // The FK is now validated.
    let after: bool = sqlx::query_scalar(
        "SELECT convalidated FROM pg_constraint \
         WHERE conname = 'portfolio_trends_metric_name_fkey'",
    )
    .fetch_one(&pool)
    .await
    .expect("read convalidated");
    assert!(
        after,
        "00263 must leave portfolio_trends_metric_name_fkey VALIDATED"
    );

    // The legacy orphan row is preserved — the fix is non-destructive.
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM portfolio_trends WHERE metric_name = 'legacy_freeform_metric'",
    )
    .fetch_one(&pool)
    .await
    .expect("count orphan rows");
    assert_eq!(
        kept, 1,
        "the legacy orphan row must be preserved, not deleted"
    );
}

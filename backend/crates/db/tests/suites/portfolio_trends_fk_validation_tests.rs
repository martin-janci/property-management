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

use crate::common::set_ctx;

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

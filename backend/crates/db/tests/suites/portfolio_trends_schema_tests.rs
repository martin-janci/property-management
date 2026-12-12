//! Regression tests for the 00252 portfolio_trends reconcile.
//!
//! Two concerns, both exercised against a real database so the schema and the
//! `PortfolioAnalyticsRepository` SQL agree:
//!
//! 1. Org-level trend upserts (`building_id IS NULL`) must UPDATE the existing
//!    row, not insert a duplicate. This depends on the
//!    `UNIQUE NULLS NOT DISTINCT` constraint (PG15+; the PPT stack is PG16+):
//!    a plain `UNIQUE` treats two NULL `building_id`s as distinct, so the
//!    `ON CONFLICT` upsert in `record_trend` would miss and insert a second row.
//! 2. The backfill must not surface a fabricated `0` reading for legacy
//!    trend-analysis rows that have no `end_value`. 00252 is immutable (already
//!    applied in long-lived DBs), so the forward migration 00256 deletes those
//!    fabricated-zero legacy rows; this test exercises 00252 + 00256 together.

use chrono::NaiveDate;
use db::models::portfolio_analytics::{AggregationPeriod, RecordTrend};
use db::repositories::PortfolioAnalyticsRepository;
use rust_decimal::Decimal;
use sqlx::PgPool;

use crate::common::{seed_org, set_ctx};

/// Org-level (`building_id IS NULL`) `record_trend` for the same
/// (org, metric, recorded_at, period_type) must hit the existing row via
/// `ON CONFLICT ... DO UPDATE` and overwrite its value — not create a second
/// row. Proves `UNIQUE NULLS NOT DISTINCT` treats the NULL building_id as equal.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn org_level_trend_upsert_updates_existing_row(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-upsert-null-bid").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    let recorded_at = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
    let record = |value: i64| RecordTrend {
        building_id: None, // org-level -> building_id IS NULL
        metric_name: "occupancy_rate".into(),
        recorded_at,
        value: Decimal::new(value, 0),
        period_type: AggregationPeriod::Monthly,
        currency: "EUR".into(),
        notes: None,
    };

    let first = repo
        .record_trend(org, record(80))
        .await
        .expect("first record_trend");
    assert_eq!(first.value, Decimal::new(80, 0));
    assert_eq!(first.building_id, None);

    // Same conflict key, new value: must UPDATE the same row.
    let second = repo
        .record_trend(org, record(85))
        .await
        .expect("second record_trend");
    assert_eq!(
        second.id, first.id,
        "org-level upsert must hit the same row, not insert a duplicate"
    );
    assert_eq!(second.value, Decimal::new(85, 0));

    let trends = repo
        .get_trends(org, "occupancy_rate", None, None, None)
        .await
        .expect("get_trends");
    assert_eq!(
        trends.len(),
        1,
        "org-level upsert must not create a duplicate row (UNIQUE NULLS NOT DISTINCT)"
    );
    assert_eq!(trends[0].value, Decimal::new(85, 0));
    assert_eq!(trends[0].previous_value, None);
}

/// A legacy trend-analysis row with NO `end_value` carries no scalar that can
/// become a real `value`. 00252 backfills it to a fabricated `0`; the forward
/// migration 00256 then EXCLUDES it (delete) so it is never surfaced as a real
/// reading. A sibling legacy row that *does* have an `end_value` is carried
/// over by 00252 as `value = end_value` and left untouched by 00256.
///
/// Simulates the pre-00252 state by relaxing the NOT NULLs that 00252 adds,
/// inserting legacy-shaped rows, then re-applying 00252 then 00256 (both
/// idempotent) — the same re-apply pattern as
/// `portfolio_alert_rules_schema_tests`.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn legacy_trend_without_end_value_is_excluded_not_zero(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-legacy-backfill").await;

    // `value` / `recorded_at` are only NOT NULL after 00252; relax them so we
    // can insert rows the way they existed before the reconcile backfill ran.
    sqlx::raw_sql(
        "ALTER TABLE portfolio_trends \
             ALTER COLUMN value DROP NOT NULL, \
             ALTER COLUMN recorded_at DROP NOT NULL",
    )
    .execute(&pool)
    .await
    .expect("relax NOT NULL to simulate legacy rows");

    // Distinct metric_names: legacy rows have no recorded_at yet, and
    // `unique_portfolio_trend_point` is NULLS NOT DISTINCT, so two rows with the
    // same metric and NULL recorded_at would collide before the backfill runs.

    // (a) legacy row WITH a real end_value -> must survive as value = end_value.
    sqlx::query(
        "INSERT INTO portfolio_trends \
             (organization_id, metric_name, trend_start, trend_end, end_value, value, recorded_at) \
         VALUES ($1, 'occupancy_rate', '2026-01-01', '2026-01-31', 91.5, NULL, NULL)",
    )
    .bind(org)
    .execute(&pool)
    .await
    .expect("insert legacy row with end_value");

    // (b) legacy row with NO end_value -> must be EXCLUDED, never surfaced as 0.
    sqlx::query(
        "INSERT INTO portfolio_trends \
             (organization_id, metric_name, trend_start, trend_end, end_value, value, recorded_at) \
         VALUES ($1, 'collection_rate', '2026-02-01', '2026-02-28', NULL, NULL, NULL)",
    )
    .bind(org)
    .execute(&pool)
    .await
    .expect("insert legacy row without end_value");

    // Re-apply 00252's backfill + reconcile (idempotent) over the legacy rows.
    // 00252 fabricates `value = 0` for the no-end_value row; 00256 then deletes
    // it. Apply both, in order, to exercise the full reconcile + correction.
    sqlx::raw_sql(include_str!(
        "../../migrations/00252_reconcile_portfolio_trends_and_comparisons.sql"
    ))
    .execute(&pool)
    .await
    .expect("re-apply 00252");
    sqlx::raw_sql(include_str!(
        "../../migrations/00256_portfolio_trends_exclude_endless_legacy_backfill.sql"
    ))
    .execute(&pool)
    .await
    .expect("re-apply 00256");

    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // Row (a): carried over as a real point, value = end_value.
    let kept = repo
        .get_trends(org, "occupancy_rate", None, None, None)
        .await
        .expect("get_trends occupancy_rate");
    assert_eq!(kept.len(), 1, "legacy row with an end_value must survive");
    assert_eq!(kept[0].value, Decimal::new(915, 1)); // 91.5, from end_value
    assert_eq!(
        kept[0].recorded_at,
        NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        "recorded_at backfilled from trend_end"
    );

    // Row (b): no end_value -> excluded, NOT returned as a fabricated 0.
    let dropped = repo
        .get_trends(org, "collection_rate", None, None, None)
        .await
        .expect("get_trends collection_rate");
    assert!(
        dropped.is_empty(),
        "the no-end_value legacy row must be excluded, not backfilled to a real 0 (got {dropped:?})"
    );
}

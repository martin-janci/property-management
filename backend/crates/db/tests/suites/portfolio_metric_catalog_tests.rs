//! Migration 00255 — portfolio KPI metric catalog + `portfolio_trends.currency`
//! NOT NULL DEFAULT.
//!
//! Before 00255 `portfolio_trends.metric_name` was free-form and `currency` was
//! a nullable VARCHAR(3): there was no canonical metric vocabulary and a trend
//! could be recorded with a NULL currency. These tests pin the catalog seed,
//! the currency default/NOT-NULL, and the catalog FK enforcement.

use db::models::portfolio_analytics::{AggregationPeriod, MetricUnit, RecordTrend};
use db::repositories::PortfolioAnalyticsRepository;
use rust_decimal::Decimal;
use sqlx::PgPool;

use crate::common::{seed_org, set_ctx};

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn metric_catalog_is_seeded_with_canonical_kpis(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    let all = repo.list_metric_catalog(false).await.expect("list catalog");
    assert!(
        all.len() >= 20,
        "expected the canonical KPI catalog to be seeded, got {}",
        all.len()
    );

    // A non-monetary rate metric.
    let occ = repo
        .get_metric_catalog_entry("occupancy_rate")
        .await
        .expect("query occupancy_rate")
        .expect("occupancy_rate is seeded");
    assert_eq!(occ.unit, MetricUnit::Percent);
    assert!(!occ.is_monetary);
    assert!(matches!(
        occ.default_period_type,
        AggregationPeriod::Monthly
    ));

    // A monetary metric — currency is meaningful here.
    let noi = repo
        .get_metric_catalog_entry("net_operating_income")
        .await
        .expect("query noi")
        .expect("net_operating_income is seeded");
    assert_eq!(noi.unit, MetricUnit::Currency);
    assert!(noi.is_monetary);

    // Unknown metric returns None.
    assert!(repo
        .get_metric_catalog_entry("definitely_not_a_metric")
        .await
        .expect("query unknown")
        .is_none());
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn active_only_filter_hides_retired_metrics(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // Retire one catalog entry.
    sqlx::query("UPDATE portfolio_metric_catalog SET is_active = false WHERE metric_name = 'complaints_count'")
        .execute(&pool)
        .await
        .expect("retire metric");

    let active = repo.list_metric_catalog(true).await.expect("list active");
    assert!(
        active.iter().all(|m| m.metric_name != "complaints_count"),
        "active_only must exclude the retired metric"
    );

    let all = repo.list_metric_catalog(false).await.expect("list all");
    assert!(
        all.iter().any(|m| m.metric_name == "complaints_count"),
        "the retired metric must still be listed when active_only = false"
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn record_trend_defaults_currency_to_eur(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-currency").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    let trend = repo
        .record_trend(
            org,
            RecordTrend {
                building_id: None,
                metric_name: "occupancy_rate".into(),
                recorded_at: chrono::NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
                value: Decimal::new(925, 1), // 92.5%
                period_type: AggregationPeriod::Monthly,
                currency: default_currency(),
                notes: None,
            },
        )
        .await
        .expect("record trend");

    // currency is now a non-optional String defaulting to EUR.
    assert_eq!(trend.currency, "EUR");

    // The column default + NOT NULL also hold for a raw insert that omits
    // currency entirely.
    let raw_currency: String = sqlx::query_scalar(
        r#"
        INSERT INTO portfolio_trends (organization_id, metric_name, recorded_at, value, period_type)
        VALUES ($1, 'cap_rate', DATE '2026-02-28', 5.5, 'monthly')
        RETURNING currency
        "#,
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .expect("raw insert without currency");
    assert_eq!(raw_currency, "EUR");
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn trend_metric_name_must_reference_catalog(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-fk").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    let err = repo
        .record_trend(
            org,
            RecordTrend {
                building_id: None,
                metric_name: "not_a_catalog_metric".into(),
                recorded_at: chrono::NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
                value: Decimal::new(100, 0),
                period_type: AggregationPeriod::Monthly,
                currency: default_currency(),
                notes: None,
            },
        )
        .await;

    assert!(
        err.is_err(),
        "recording a trend with a metric_name absent from the catalog must be rejected by the FK"
    );
}

fn default_currency() -> String {
    "EUR".to_string()
}

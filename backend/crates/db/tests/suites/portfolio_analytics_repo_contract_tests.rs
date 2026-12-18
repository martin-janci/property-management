//! Contract smoke tests for `PortfolioAnalyticsRepository` trend and comparison
//! methods (Epic 140 stories 140.4 / 140.5), run against a real database so the
//! repository SQL and the live schema stay in agreement.
//!
//! Scope — the method contracts not already pinned elsewhere:
//!
//!   * `record_trend` change_pct derivation: the non-zero previous branch
//!     (`((value - prev) / prev) * 100`) AND the `prev == 0` guard branch that
//!     must yield a `Some(0)` change — never a divide-by-zero or NULL.
//!   * `get_trends` filtering: building_id scoping, inclusive date range, and
//!     the ascending `recorded_at` ordering contract.
//!   * The property-comparison CRUD surface — `create_comparison`,
//!     `get_comparison` (incl. org scoping), `list_comparisons` (incl. the
//!     `saved_only` filter), and `delete_comparison`.
//!
//! Already covered elsewhere (intentionally NOT duplicated here):
//!   * The catalog FK on new trend writes — rejecting a `metric_name` absent
//!     from `portfolio_metric_catalog` — is pinned by
//!     `portfolio_metric_catalog_tests::trend_metric_name_must_reference_catalog`.
//!   * `record_trend`'s `currency` default and the org-level upsert are pinned
//!     by `portfolio_metric_catalog_tests` / `portfolio_trends_schema_tests`.

use chrono::NaiveDate;
use db::models::portfolio_analytics::{AggregationPeriod, CreatePropertyComparison, RecordTrend};
use db::repositories::PortfolioAnalyticsRepository;
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{seed_org, set_ctx};

/// Seed a minimal `active` user and return its id — needed for
/// `property_comparisons.created_by` (FK -> users(id), 00252).
async fn seed_user(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO users (email, password_hash, name) VALUES ($1, 'x', 'Analyst') RETURNING id",
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .expect("seed user")
}

/// Seed a building in `org` and return its id — needed for building-scoped
/// trends (`portfolio_trends.building_id` FK -> buildings(id), 00252).
async fn seed_building(pool: &PgPool, org: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO buildings (organization_id, name, street, city, postal_code, country) \
         VALUES ($1, $2, 'Street 1', 'City', '00000', 'SK') RETURNING id",
    )
    .bind(org)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("seed building")
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, d).unwrap()
}

/// An org-level (`building_id IS NULL`) monthly `occupancy_rate` reading.
fn org_trend(recorded_at: NaiveDate, value: i64) -> RecordTrend {
    RecordTrend {
        building_id: None,
        metric_name: "occupancy_rate".into(),
        recorded_at,
        value: Decimal::new(value, 0),
        period_type: AggregationPeriod::Monthly,
        currency: "EUR".into(),
        notes: None,
    }
}

/// `record_trend` with a non-zero previous reading must populate
/// `previous_value` from the prior point and compute
/// `change_pct = ((value - prev) / prev) * 100`. Also pins the first-point
/// "no previous / no change" base case.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn record_trend_computes_change_pct_from_nonzero_previous(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-change-pct").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // First point: no earlier reading -> no previous, no change.
    let first = repo
        .record_trend(org, org_trend(day(15), 100))
        .await
        .expect("first record_trend");
    assert_eq!(first.value, Decimal::new(100, 0));
    assert_eq!(first.previous_value, None, "first point has no previous");
    assert_eq!(first.change_pct, None, "first point has no change_pct");

    // Later point (strictly greater recorded_at) picks up the first as previous.
    let second = repo
        .record_trend(org, org_trend(day(28), 150))
        .await
        .expect("second record_trend");
    assert_eq!(
        second.previous_value,
        Some(Decimal::new(100, 0)),
        "previous_value must be the prior reading"
    );
    assert_eq!(
        second.change_pct,
        Some(Decimal::from(50)),
        "change_pct = ((150 - 100) / 100) * 100 = 50"
    );
}

/// The `prev == 0` guard branch in `record_trend`: when the prior reading is
/// exactly zero, dividing by it would panic/overflow, so the repository must
/// short-circuit to `change_pct = Some(0)` (a real, defined 0% change) rather
/// than return NULL or error.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn record_trend_zero_previous_yields_zero_change_pct(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-zero-prev").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // Prior reading is exactly 0.
    repo.record_trend(org, org_trend(day(15), 0))
        .await
        .expect("record zero baseline");

    // Next reading sees a zero previous -> must NOT divide by zero.
    let next = repo
        .record_trend(org, org_trend(day(28), 50))
        .await
        .expect("record_trend over a zero previous must succeed, not panic/error");

    assert_eq!(
        next.previous_value,
        Some(Decimal::ZERO),
        "previous_value must reflect the zero baseline"
    );
    assert_eq!(
        next.change_pct,
        Some(Decimal::ZERO),
        "prev == 0 branch must yield a defined 0% change, never a divide-by-zero or NULL"
    );
}

/// `get_trends` filtering contract: building_id scoping, inclusive `from`/`to`
/// date bounds, and ascending `recorded_at` ordering.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn get_trends_filters_by_building_and_date_range(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "trend-get-filters").await;
    let building = seed_building(&pool, org, "Trend Tower").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // One org-level point and two building-scoped points, inserted out of order.
    repo.record_trend(org, org_trend(day(10), 80))
        .await
        .expect("org-level point");
    for (d, v) in [(day(20), 70), (day(5), 60)] {
        repo.record_trend(
            org,
            RecordTrend {
                building_id: Some(building),
                metric_name: "occupancy_rate".into(),
                recorded_at: d,
                value: Decimal::new(v, 0),
                period_type: AggregationPeriod::Monthly,
                currency: "EUR".into(),
                notes: None,
            },
        )
        .await
        .expect("building-level point");
    }

    // No building filter -> all three points for the metric, ordered ascending.
    let all = repo
        .get_trends(org, "occupancy_rate", None, None, None)
        .await
        .expect("get_trends unfiltered");
    assert_eq!(
        all.len(),
        3,
        "unfiltered query returns org + building points"
    );
    let dates: Vec<NaiveDate> = all.iter().map(|t| t.recorded_at).collect();
    assert_eq!(
        dates,
        vec![day(5), day(10), day(20)],
        "results must be ordered by recorded_at ASC"
    );

    // building filter -> only the two building-scoped points.
    let building_only = repo
        .get_trends(org, "occupancy_rate", Some(building), None, None)
        .await
        .expect("get_trends building filter");
    assert_eq!(
        building_only.len(),
        2,
        "building filter excludes org-level point"
    );
    assert!(
        building_only
            .iter()
            .all(|t| t.building_id == Some(building)),
        "every returned row must belong to the filtered building"
    );

    // Inclusive date range [day(10), day(20)] -> drops the day(5) point.
    let ranged = repo
        .get_trends(org, "occupancy_rate", None, Some(day(10)), Some(day(20)))
        .await
        .expect("get_trends date range");
    assert_eq!(ranged.len(), 2, "date range is inclusive of both bounds");
    assert!(
        ranged
            .iter()
            .all(|t| t.recorded_at >= day(10) && t.recorded_at <= day(20)),
        "no row may fall outside the inclusive date range"
    );

    // An unknown metric yields an empty vec, not an error.
    let none = repo
        .get_trends(org, "net_operating_income", None, None, None)
        .await
        .expect("get_trends unknown metric");
    assert!(
        none.is_empty(),
        "a metric with no recorded points returns empty"
    );
}

/// Full CRUD round-trip for property comparisons: create, read (with org
/// scoping), list (with the `saved_only` filter), and delete.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn comparison_crud_roundtrip(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "comparison-crud").await;
    let other_org = seed_org(&pool, "comparison-crud-other").await;
    let user = seed_user(&pool, "analyst@comparison.test").await;
    let building = seed_building(&pool, org, "Compare Tower").await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // create_comparison — a saved comparison.
    let created = repo
        .create_comparison(
            org,
            user,
            CreatePropertyComparison {
                name: "Q1 occupancy".into(),
                description: Some("quarter one".into()),
                building_ids: vec![building],
                comparison_period_start: day(1),
                comparison_period_end: day(31),
                metrics_to_compare: vec!["occupancy_rate".into(), "net_operating_income".into()],
                is_saved: true,
            },
        )
        .await
        .expect("create_comparison");
    assert_eq!(created.name, "Q1 occupancy");
    assert_eq!(created.building_ids, vec![building]);
    assert_eq!(created.metrics_to_compare.len(), 2);
    assert!(created.is_saved);
    assert_eq!(created.created_by, Some(user));
    assert!(created.comparison_results.is_none(), "results start unset");
    assert!(created.rankings.is_none(), "rankings start unset");

    // get_comparison — found within its org.
    let fetched = repo
        .get_comparison(created.id, org)
        .await
        .expect("get_comparison")
        .expect("comparison exists in its own org");
    assert_eq!(fetched.id, created.id);

    // get_comparison — org-scoped: a foreign org cannot read it.
    let cross = repo
        .get_comparison(created.id, other_org)
        .await
        .expect("get_comparison cross-org");
    assert!(
        cross.is_none(),
        "a comparison must not be visible to another org"
    );

    // A second, unsaved comparison for the list/filter assertions.
    let unsaved = repo
        .create_comparison(
            org,
            user,
            CreatePropertyComparison {
                name: "ad-hoc".into(),
                description: None,
                building_ids: vec![building],
                comparison_period_start: day(1),
                comparison_period_end: day(31),
                metrics_to_compare: vec!["occupancy_rate".into()],
                is_saved: false,
            },
        )
        .await
        .expect("create unsaved comparison");

    // list_comparisons — all comparisons for the org.
    let all = repo
        .list_comparisons(org, false)
        .await
        .expect("list_comparisons all");
    assert_eq!(
        all.len(),
        2,
        "both comparisons listed when saved_only = false"
    );

    // list_comparisons — saved_only hides the ad-hoc one.
    let saved = repo
        .list_comparisons(org, true)
        .await
        .expect("list_comparisons saved_only");
    assert_eq!(saved.len(), 1, "saved_only must return only is_saved rows");
    assert_eq!(saved[0].id, created.id);
    assert!(saved.iter().all(|c| c.id != unsaved.id));

    // delete_comparison — removes it and reports the deletion.
    assert!(
        repo.delete_comparison(created.id, org)
            .await
            .expect("delete_comparison"),
        "deleting an existing comparison returns true"
    );
    assert!(
        repo.get_comparison(created.id, org)
            .await
            .expect("get after delete")
            .is_none(),
        "the comparison must be gone after delete"
    );

    // delete_comparison — a second delete (or wrong org) reports no-op.
    assert!(
        !repo
            .delete_comparison(created.id, org)
            .await
            .expect("delete missing comparison"),
        "deleting an absent comparison returns false"
    );
}

/// Insert a minimal `property_performance_metrics` row for `building`, with a
/// caller-chosen `period_start` so ordering (`period_start DESC`) is
/// deterministic. Only the always-present / defaulted columns are set — the
/// rest fall back to their schema defaults or NULL, enough to decode into
/// `PropertyPerformanceMetrics` on read.
async fn seed_metrics_row(pool: &PgPool, org: Uuid, building: Uuid, period_start: NaiveDate) {
    let period_end = period_start
        .checked_add_days(chrono::Days::new(27))
        .expect("period_end");
    sqlx::query(
        r#"INSERT INTO property_performance_metrics
               (organization_id, building_id, period_type, period_start, period_end,
                occupancy_rate, total_units, occupied_units)
           VALUES ($1, $2, 'monthly', $3, $4, 95.0, 10, 9)"#,
    )
    .bind(org)
    .bind(building)
    .bind(period_start)
    .bind(period_end)
    .execute(pool)
    .await
    .expect("seed metrics row");
}

/// Regression for the former hard-coded `LIMIT 100` in `list_property_metrics`
/// (issue #4157). Pins the two halves of the pagination fix:
///   * `list_property_metrics` honours the `limit`/`offset` page window — so a
///     portfolio can page past the first page instead of being silently
///     truncated at 100 with no offset.
///   * `count_property_metrics` reports the full matching total, independent of
///     the page window, so a client can tell more rows exist.
///
/// Three rows with distinct `period_start`s let a page size of 2 split the set
/// across two pages; the pre-fix signature took no `limit`/`offset` and had no
/// count method, so this test cannot even compile against the old repo — which
/// is the "fails-before-fix" half of the IG3 TDD split (`test:` then `fix:`).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn list_property_metrics_paginates_and_count_reports_full_total(pool: PgPool) {
    set_ctx(&pool, None, None, true).await;
    let org = seed_org(&pool, "pa-metrics-page").await;
    let building = seed_building(&pool, org, "Metrics Tower").await;
    // Oldest -> newest; `ORDER BY period_start DESC` returns newest first.
    seed_metrics_row(&pool, org, building, day(1)).await;
    seed_metrics_row(&pool, org, building, day(10)).await;
    seed_metrics_row(&pool, org, building, day(20)).await;
    let repo = PortfolioAnalyticsRepository::new(pool.clone());

    // count is independent of any page window.
    let total = repo
        .count_property_metrics(org, None, None)
        .await
        .expect("count_property_metrics");
    assert_eq!(total, 3, "count reports every matching row, not a page");

    // First page: newest two (period_start DESC).
    let page1 = repo
        .list_property_metrics(org, None, None, 2, 0)
        .await
        .expect("list page 1");
    assert_eq!(page1.len(), 2, "limit=2 returns exactly two rows");
    assert_eq!(page1[0].period_start, day(20));
    assert_eq!(page1[1].period_start, day(10));

    // Second page via offset reaches the row a bare `LIMIT` could never expose
    // without an offset.
    let page2 = repo
        .list_property_metrics(org, None, None, 2, 2)
        .await
        .expect("list page 2");
    assert_eq!(page2.len(), 1, "offset=2 leaves one trailing row");
    assert_eq!(page2[0].period_start, day(1));

    // building_id filter narrows both list and count to the same subset.
    let filtered_total = repo
        .count_property_metrics(org, Some(building), None)
        .await
        .expect("count filtered");
    assert_eq!(filtered_total, 3);
    let other_building = seed_building(&pool, org, "Empty Annex").await;
    let none = repo
        .count_property_metrics(org, Some(other_building), None)
        .await
        .expect("count empty building");
    assert_eq!(none, 0, "a building with no metrics counts zero");
}

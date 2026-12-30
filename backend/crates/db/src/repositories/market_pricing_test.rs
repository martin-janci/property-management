//! Regression test for the market-pricing dashboard DB-error swallow
//! (code-review finding `api-core-market-pricing-db-error-swallow`).
//!
//! `MarketPricingRepository::get_portfolio_summary` built its
//! `units_below_market` / `units_above_market` counts with a query that
//! referenced a non-existent column (`u.current_rent`) and then terminated in
//! `.unwrap_or((0, 0))`. Every sibling query in the same function propagates
//! its error via `map_err(AppError::Database)?`; this one alone swallowed it.
//! The effect was a latent bug hidden behind the swallow: the query failed at
//! runtime on every call, so the dashboard always reported `0` units below and
//! `0` above market regardless of the data.
//!
//! This test seeds one unit priced below its recommendation and one priced
//! above, then asserts the counts are `1` / `1`. Before the fix the swallowed
//! query yields `(0, 0)` and the assertions fail.

#[cfg(test)]
mod tests {
    use crate::repositories::market_pricing::MarketPricingRepository;
    use rust_decimal::Decimal;
    use sqlx::Row;
    use uuid::Uuid;

    async fn make_org(pool: &sqlx::PgPool, slug: &str) -> Uuid {
        sqlx::query(
            "INSERT INTO organizations (name, slug, contact_email) \
             VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(slug)
        .bind(slug)
        .bind(format!("{slug}@example.com"))
        .fetch_one(pool)
        .await
        .unwrap()
        .get("id")
    }

    async fn make_building(pool: &sqlx::PgPool, org_id: Uuid) -> Uuid {
        sqlx::query(
            "INSERT INTO buildings (organization_id, street, city, postal_code, country) \
             VALUES ($1, 'Pricing Ave 1', 'Bratislava', '81101', 'SK') RETURNING id",
        )
        .bind(org_id)
        .fetch_one(pool)
        .await
        .unwrap()
        .get("id")
    }

    async fn make_unit(pool: &sqlx::PgPool, building_id: Uuid, designation: &str) -> Uuid {
        sqlx::query(
            "INSERT INTO units (building_id, designation, floor, size_sqm, unit_type) \
             VALUES ($1, $2, 2, 60.0, 'apartment') RETURNING id",
        )
        .bind(building_id)
        .bind(designation)
        .fetch_one(pool)
        .await
        .unwrap()
        .get("id")
    }

    /// Set the unit's current rent (an open-ended `unit_pricing_history` row).
    async fn set_current_rent(pool: &sqlx::PgPool, unit_id: Uuid, rent: i64) {
        sqlx::query(
            "INSERT INTO unit_pricing_history (unit_id, effective_date, monthly_rent, currency) \
             VALUES ($1, CURRENT_DATE, $2, 'EUR')",
        )
        .bind(unit_id)
        .bind(Decimal::new(rent, 0))
        .execute(pool)
        .await
        .unwrap();
    }

    /// Create a pending pricing recommendation with the given optimal price.
    async fn add_pending_recommendation(pool: &sqlx::PgPool, unit_id: Uuid, optimal: i64) {
        sqlx::query(
            "INSERT INTO pricing_recommendations \
                (unit_id, min_price, optimal_price, max_price, currency, status) \
             VALUES ($1, $2, $3, $4, 'EUR', 'pending')",
        )
        .bind(unit_id)
        .bind(Decimal::new(optimal - 100, 0))
        .bind(Decimal::new(optimal, 0))
        .bind(Decimal::new(optimal + 100, 0))
        .execute(pool)
        .await
        .unwrap();
    }

    /// The portfolio summary must count units whose recommended price sits above
    /// their current rent as "below market" and those below as "above market".
    /// Pre-fix the underlying query errored and the error was swallowed into
    /// `(0, 0)`, so both counts came back zero.
    #[sqlx::test(migrator = "crate::MIGRATOR")]
    async fn portfolio_summary_counts_units_below_and_above_market(pool: sqlx::PgPool) {
        let repo = MarketPricingRepository::new(pool.clone());
        let org = make_org(&pool, "portfolio-counts-org").await;
        let building = make_building(&pool, org).await;

        // Unit priced below market: current rent 1000, recommended 1200.
        let below = make_unit(&pool, building, "BELOW").await;
        set_current_rent(&pool, below, 1000).await;
        add_pending_recommendation(&pool, below, 1200).await;

        // Unit priced above market: current rent 1000, recommended 800.
        let above = make_unit(&pool, building, "ABOVE").await;
        set_current_rent(&pool, above, 1000).await;
        add_pending_recommendation(&pool, above, 800).await;

        let summary = repo
            .get_portfolio_summary(org, None)
            .await
            .expect("get_portfolio_summary must propagate, not swallow, DB errors");

        assert_eq!(
            summary.units_below_market, 1,
            "expected exactly one unit below market (recommended > current rent)"
        );
        assert_eq!(
            summary.units_above_market, 1,
            "expected exactly one unit above market (recommended < current rent)"
        );
    }
}

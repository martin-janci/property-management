//! Helper functions for the reports routes (Epic 55 / Story 88.5).
//!
//! Row-count estimation (sync vs async export) and the RLS-scoped
//! building-name lookup. Report rendering lives in
//! `services::report_generator`.

use api_core::extractors::RlsConnection;
use chrono::NaiveDate;
use db::{
    repositories::{FaultRepository, MeterRepository, UnitRepository, VoteRepository},
    DbPool,
};
use uuid::Uuid;

use crate::state::AppState;

/// Get building name by ID if provided.
///
/// RLS-scoped: callers pass their request's `RlsConnection` so the lookup is
/// constrained to buildings the authenticated tenant can see (prevents leaking
/// a building name across tenants via an arbitrary id).
pub(super) async fn get_building_name(
    state: &AppState,
    rls: &mut RlsConnection,
    building_id: Option<Uuid>,
) -> Option<String> {
    if let Some(id) = building_id {
        let org_id = rls.tenant_id();
        let is_super_admin = rls.is_super_admin();
        let result = state
            .building_repo
            .find_by_id_rls(&mut **rls.conn(), id)
            .await;
        // Explicit org filter: `buildings` RLS is not FORCEd, so the owner
        // role would otherwise see (and leak the name of) any org's building.
        result
            .ok()
            .flatten()
            .filter(|b| is_super_admin || b.organization_id == org_id)
            .and_then(|b| b.name)
    } else {
        None
    }
}

/// Estimate row count for a report based on type and parameters (Story 88.5).
///
/// Returns an estimated row count to decide between sync and async processing.
/// For sync generation, we want reports with less than SYNC_REPORT_ROW_THRESHOLD rows.
///
/// A failed count/aggregate query is **propagated**, not swallowed. Previously
/// each arm ended in `.unwrap_or(0)`, so a transient DB error produced a
/// zero-row estimate — which is always below `SYNC_REPORT_ROW_THRESHOLD` and
/// therefore silently misrouted a genuinely large export onto the synchronous
/// inline path (and masked the DB fault as a "small" report). The caller now
/// maps the error to a 500.
///
/// Takes the raw pool rather than `&AppState` so the count path is unit-testable
/// (the pool-wrapper repositories are cheap to construct).
pub(super) async fn estimate_report_row_count(
    db: &DbPool,
    report_type: &str,
    organization_id: Uuid,
    building_id: Option<Uuid>,
    from_date: Option<NaiveDate>,
    to_date: Option<NaiveDate>,
) -> Result<i64, sqlx::Error> {
    // Default date range for estimation
    let to = to_date.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let from =
        from_date.unwrap_or_else(|| to - chrono::Duration::days(super::DEFAULT_FAULT_REPORT_DAYS));

    let rows = match report_type {
        "faults" => {
            // Estimate based on fault count for the organization/building
            FaultRepository::new(db.clone())
                .count_by_organization(organization_id)
                .await?
        }
        "voting" => {
            // Get count of votes in the date range
            VoteRepository::new(db.clone())
                .get_participation_report(organization_id, building_id, from, to)
                .await?
                .len() as i64
        }
        "occupancy" => {
            // Estimate based on unit count (one row per unit in the report)
            UnitRepository::new(db.clone())
                .count_by_organization(organization_id)
                .await?
        }
        "consumption" => {
            // Estimate based on meter count (consumption data per meter)
            // This is a rough estimate; actual rows depend on date range granularity
            MeterRepository::new(db.clone())
                .list_meters_for_building(building_id.unwrap_or(Uuid::nil()), 1, 0)
                .await?
                .total
        }
        _ => 0,
    };
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: a failed count/aggregate query in the export row-count
    /// estimate must be **propagated**, not swallowed to `0`.
    ///
    /// The pre-fix code ended every match arm in `.unwrap_or(0)`, so a DB error
    /// produced a zero-row estimate. Zero is always below
    /// `SYNC_REPORT_ROW_THRESHOLD`, so a genuinely large export was silently
    /// misrouted onto the synchronous inline path and the DB fault was masked as
    /// a "small" report. With the pool closed every underlying query errors, so
    /// the estimate must return `Err` for every report type.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn estimate_row_count_propagates_db_error(pool: sqlx::PgPool) {
        pool.close().await;

        for report_type in ["faults", "voting", "occupancy", "consumption"] {
            let result =
                estimate_report_row_count(&pool, report_type, Uuid::new_v4(), None, None, None)
                    .await;
            assert!(
                result.is_err(),
                "{report_type}: a failed count query must propagate as Err, got {result:?}"
            );
        }
    }

    /// Happy path: against a healthy DB, an org with no data estimates to 0 rows
    /// and returns `Ok` — the success branch still yields a count.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn estimate_row_count_ok_for_empty_org(pool: sqlx::PgPool) {
        let rows = estimate_report_row_count(&pool, "faults", Uuid::new_v4(), None, None, None)
            .await
            .expect("count query against a healthy DB must succeed");
        assert_eq!(rows, 0, "an org with no faults estimates to 0 rows");
    }
}

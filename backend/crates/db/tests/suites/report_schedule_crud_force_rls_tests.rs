//! RLS regression test for the report-schedule **CRUD** path under FORCE ROW
//! LEVEL SECURITY — back-fill of PR #3985 fix #35
//! (`docs/validation/fix-to-test-map-pr-3985.md`, P1 item 4).
//!
//! Background
//! ----------
//! `report_schedules` (migration 00162) carries FORCE ROW LEVEL SECURITY with
//! an org-scoped policy, and the production api-server connects as the table
//! OWNER — bound by FORCE, no BYPASSRLS. PR #3985 fixed the request-handler CRUD
//! path (`routes/reports/schedules.rs` + `repositories/report_schedule.rs`) to
//! run on the caller's RLS connection with its tenant context set; before the
//! fix, FORCE RLS made every create/list/get/update/delete match zero rows or
//! fail its `WITH CHECK`.
//!
//! The pre-existing `report_schedule_scheduler_rls_tests.rs` covers only the
//! *scheduler* due-work loop (`get_due_schedules` / `record_execution` /
//! `advance_after_run`). The handler-facing CRUD methods
//! (`create`, `list_by_org`, `get_by_id_scoped`, `update_schedule`,
//! `delete_scoped`) shipped with no regression test — this file is that
//! back-fill.
//!
//! What it proves (all against a `NOSUPERUSER NOBYPASSRLS` role so FORCE
//! actually binds — the `#[sqlx::test]` superuser is RLS-exempt, so a
//! behavioral assertion on it would pass vacuously; same role-switch discipline
//! as `report_schedule_scheduler_rls_tests.rs`):
//!
//!   1. **Deny-all reproduction** — role bound, NO tenant context set (the exact
//!      pre-fix behavior when CRUD ran off the RLS context): `create` is
//!      rejected by the policy `WITH CHECK`.
//!   2. **Fix** — under `set_tenant_context(org_a)`, `create` succeeds and
//!      `list_by_org` / `get_by_id_scoped` see the row.
//!   3. **Cross-tenant isolation** — under `set_tenant_context(org_b)` the row
//!      is invisible (`get_by_id_scoped` → `None`, `list_by_org` excludes it)
//!      and un-writable (`update_schedule` → `NotFound`, `delete_scoped` →
//!      `false`); the org-A row is untouched.
//!   4. **Round-trip under the owning tenant** — back under `org_a`,
//!      `update_schedule` mutates the row and `delete_scoped` removes it.

use crate::common::{seed_org, set_ctx};
use db::models::report_schedule::NewReportSchedule;
use db::repositories::ReportScheduleRepository;
use sqlx::PgPool;
use uuid::Uuid;

/// Grant the per-request tenant role exactly what the RLS policy needs:
/// DML on `report_schedules`, EXECUTE on the context helpers referenced by the
/// policy, and SELECT on `organizations` (FK target). Mirrors the grant block
/// in `report_schedule_scheduler_rls_tests.rs`.
async fn bind_tenant_role(pool: &PgPool) -> String {
    let role = format!("ppt_rls_rsched_crud_{}", Uuid::new_v4().simple());
    for stmt in [
        format!("CREATE ROLE \"{role}\" NOSUPERUSER NOBYPASSRLS"),
        format!(
            "GRANT SELECT, INSERT, UPDATE, DELETE ON report_schedules, report_executions TO \"{role}\""
        ),
        format!(
            "GRANT EXECUTE ON FUNCTION get_current_org_id(), is_super_admin(), \
             is_global_read_context(), set_global_read_context(BOOLEAN), \
             set_tenant_context(UUID), clear_request_context() TO \"{role}\""
        ),
        format!("GRANT SELECT ON organizations TO \"{role}\""),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(stmt))
            .execute(pool)
            .await
            .expect("grant setup");
    }
    role
}

fn new_schedule(org_id: Uuid, name: &str) -> NewReportSchedule {
    NewReportSchedule {
        organization_id: org_id,
        report_id: Uuid::new_v4(),
        name: name.to_string(),
        frequency: "daily".to_string(),
        day_of_week: None,
        day_of_month: None,
        time: "08:00".to_string(),
        timezone: "UTC".to_string(),
        format: "pdf".to_string(),
        recipients: vec!["ops@org-a.test".to_string()],
        next_run_at: None,
        cron_expression: None,
    }
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn report_schedule_crud_round_trip_under_force_rls(pool: PgPool) {
    let repo = ReportScheduleRepository::new(pool.clone());

    // --- Seed two orgs as the super-admin context (RLS-exempt). ---
    set_ctx(&pool, None, None, true).await;
    let org_a = seed_org(
        &pool,
        format!("rsched-a-{}", Uuid::new_v4().simple()).as_str(),
    )
    .await;
    let org_b = seed_org(
        &pool,
        format!("rsched-b-{}", Uuid::new_v4().simple()).as_str(),
    )
    .await;

    // --- Bind a NOSUPERUSER NOBYPASSRLS role so FORCE RLS actually applies. ---
    let role = bind_tenant_role(&pool).await;
    let mut conn = pool.acquire().await.expect("acquire");
    sqlx::query("SELECT clear_request_context()")
        .execute(&mut *conn)
        .await
        .expect("clear ctx");
    sqlx::query(sqlx::AssertSqlSafe(format!("SET ROLE \"{role}\"")))
        .execute(&mut *conn)
        .await
        .expect("set role");

    // ====================================================================
    // (1) DENY-ALL reproduction: no tenant context → create rejected by the
    //     policy WITH CHECK. This is the pre-#3985 behavior (CRUD ran off the
    //     RLS context).
    // ====================================================================
    let denied = repo
        .create(&mut conn, new_schedule(org_a, "No-context create"))
        .await;
    assert!(
        denied.is_err(),
        "FORCE RLS with no tenant context must reject the INSERT (pre-fix repro)"
    );

    // ====================================================================
    // (2) FIX: create succeeds under the owning tenant's context; reads see it.
    // ====================================================================
    db::tenant_context::set_tenant_context(&mut *conn, org_a)
        .await
        .expect("set tenant context org A");

    let created = repo
        .create(&mut conn, new_schedule(org_a, "Daily summary"))
        .await
        .expect("create under tenant context must succeed (defends fix #35)");
    assert_eq!(created.organization_id, org_a);
    assert_eq!(created.name, "Daily summary");
    let schedule_id = created.id;

    let got = repo
        .get_by_id_scoped(&mut conn, schedule_id, org_a)
        .await
        .expect("get_by_id_scoped query");
    assert!(got.is_some(), "owning tenant must read back its schedule");

    let listed = repo
        .list_by_org(&mut conn, org_a, None, None)
        .await
        .expect("list_by_org query");
    assert!(
        listed.iter().any(|s| s.id == schedule_id),
        "owning tenant's list must contain the new schedule"
    );

    // ====================================================================
    // (3) CROSS-TENANT isolation: switch to org B. The org-A schedule is
    //     invisible and un-writable.
    // ====================================================================
    db::tenant_context::set_tenant_context(&mut *conn, org_b)
        .await
        .expect("set tenant context org B");

    assert!(
        repo.get_by_id_scoped(&mut conn, schedule_id, org_b)
            .await
            .expect("cross-org get query")
            .is_none(),
        "org B must not read org A's schedule"
    );
    assert!(
        repo.list_by_org(&mut conn, org_b, None, None)
            .await
            .expect("cross-org list query")
            .iter()
            .all(|s| s.id != schedule_id),
        "org B's list must not include org A's schedule"
    );
    assert!(
        repo.update_schedule(&mut conn, schedule_id, org_b, None, None, Some(false), None)
            .await
            .is_err(),
        "org B must not update org A's schedule (NotFound)"
    );
    assert!(
        !repo
            .delete_scoped(&mut *conn, schedule_id, org_b)
            .await
            .expect("cross-org delete query"),
        "org B's delete must affect 0 rows"
    );

    // The org-A row is still intact when read under org A.
    db::tenant_context::set_tenant_context(&mut *conn, org_a)
        .await
        .expect("set tenant context org A again");
    assert!(
        repo.get_by_id_scoped(&mut conn, schedule_id, org_a)
            .await
            .expect("re-read under org A")
            .is_some(),
        "org A's schedule must survive org B's write attempts"
    );

    // ====================================================================
    // (4) ROUND-TRIP under the owning tenant: update then delete.
    // ====================================================================
    let updated = repo
        .update_schedule(
            &mut conn,
            schedule_id,
            org_a,
            Some("0 6 * * *".to_string()),
            Some(vec![
                "ops@org-a.test".to_string(),
                "board@org-a.test".to_string(),
            ]),
            Some(false),
            None,
        )
        .await
        .expect("update under owning tenant must succeed");
    assert_eq!(updated.cron_expression.as_deref(), Some("0 6 * * *"));
    assert_eq!(updated.recipients.len(), 2);
    assert!(!updated.is_active, "enabled=false must pause the schedule");
    assert_eq!(updated.status, "paused");

    assert!(
        repo.delete_scoped(&mut *conn, schedule_id, org_a)
            .await
            .expect("delete under owning tenant"),
        "owning tenant's delete must remove the row"
    );
    assert!(
        repo.get_by_id_scoped(&mut conn, schedule_id, org_a)
            .await
            .expect("post-delete read")
            .is_none(),
        "schedule must be gone after delete"
    );
}

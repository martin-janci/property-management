# pm-data — 2026-12-07

## Summary

The active sprint (Hardening & Refactor) has no analytics or event-tracking
stories, so the data lens reduces to **schema integrity** and **reporting
correctness**. The duplicate migration 00252 (automation_engine vs
reconcile_portfolio_trends_and_comparisons) is the main data risk: it wedges
backend CI, and applying it wrongly would silently break portfolio-analytics
trends/comparisons.

## Findings

- **Duplicate migration 00252** — both files carry version 252.
  `sqlx::migrate!()` is a compile-time macro that rejects duplicate versions,
  so every binary depending on `db` fails to compile on dev. PR #4024 fixes
  by renaming `00252_automation_engine.sql → 00254_automation_engine.sql`.
- **Reconcile backfill semantics** — `00252_reconcile_portfolio_trends_and_comparisons.sql`
  backfills `portfolio_trends.value` with `COALESCE(value, end_value, 0)`.
  Legacy rows where `end_value IS NULL` will appear as real zero values and
  distort trend/change_pct KPIs.
- **No analytics instrumentation in sprint** — grep for analytics/KPI/telemetry
  terms in action-list.json found nothing relevant. Product has no defined
  product-usage KPIs (onboarding completion, announcement read rates) despite
  the endpoints existing.
- **100-row cap** — Reality MyListings and portfolio analytics have no
  pagination (action-list.json line 77). KPI totals are silently truncated.
- **Cross-org global-read RLS** — `workflow_automation_rules_global_read`
  (and the 00218 report-schedule policy) widen visibility to background
  workers. A spawned worker that inherits the wrong tenant context would
  write or read cross-tenant data.

## Next actions

- **[high]** Add a CI lint on duplicate numeric migration prefixes in
  `backend/crates/db/migrations/`. Verified by seeding a deliberate duplicate.
- **[high]** Verify `_sqlx_migrations` state in dev/staging before merging
  #4024 — document a repair path if either variant is already recorded.
- **[medium]** Review the 00252 reconcile backfill: decide whether legacy NULL
  `end_value` rows should be NULL or excluded rather than reported as real 0.
  Add a sqlx test showing org-level trend upserts update existing rows.
- **[medium]** Define KPI/metric catalog for portfolio analytics
  (metric_name values, units, period_type, currency).
- **[medium]** Fix the silent 100-row cap on Reality MyListings and portfolio
  analytics; add `total_count` to the response so KPI totals are not
  truncated.
- **[low]** Audit the #3794 fire-and-forget workers for data retention and PII
  rules on `workflow_automation_logs.trigger_data` and report-execution
  history.

## Risks

- Two migrations share version 00252; renumbering can cause sqlx
  version/checksum mismatch in any environment that has already applied
  either file. Mitigation: check `_sqlx_migrations` first; prefer renumbering
  the variant not applied anywhere.
- Reconcile backfill with value=0 could appear as legitimate zero KPIs.
  Mitigation: notes flag or exclusion filter in `get_trends`.
- No schema-vs-repository contract tests means runtime drift can recur;
  past runtime schema drift in reporting/analytics took months to surface.
  Mitigation: `sqlx::test` smoke tests for each analytics repository method.

## Open questions

- Has either 00252 migration already been applied to dev/staging/prod? Not
  verified this pass.
- Which 00252 file was added first? Not inspected.
- Is there an owner-approved KPI/metric catalog for `portfolio_trends.metric_name`?
- Does legacy `portfolio_trends` hold production rows that the value=0 backfill
  affected?
- Defined retention policy for `workflow_automation_logs.trigger_data` and
  report-execution history?

## Decisions needed

- Which 00252 migration gets renumbered, and to what number (00254 per #4024)
  given that 00253 is taken. Owner: pm-backend.
- Whether to add a duplicate-migration-prefix CI lint as a required PR gate.
  Owner: pm-devops.
- Whether the next sprint includes an analytics instrumentation story. Owner:
  pm-scrum-master.

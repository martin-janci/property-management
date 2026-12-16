# pm-data — 2026-12-16

> Rotating run. Last run 2026-12-07 (9 days ago).

## Summary

The active sprint (Hardening & Refactor, two tracks after the Track 3
rescope) still has no analytics, KPI or event-tracking stories. Most items
from the 2026-12-07 run are now closed on dev: the duplicate 00252 is
renumbered to 00254, `migration-prefix-gate.yml` exists, 00255 adds the
portfolio metric catalog, and 00256 deletes the fabricated-zero legacy
rows. The remaining data risks are the **00256 delete's irreversibility**,
the **catalog's NOT VALID FK**, the **unverified 100-row cap**, and
**workflow log retention / PII**. This run did not inspect PRs #4134–#4139,
the SSO routes, or the code behind the 100-row cap or workflow logs.

## Next actions

- **[high]** Confirm the 00256 DELETE (legacy `portfolio_trends` rows with `end_value IS NULL`) is acceptable for prod. Record the affected row count and a backup or export note, since the delete cannot be undone — dep: pm-backend — DoD: Row count and backup note recorded in the migration PR or a runbook; pm-backend sign-off.
- **[medium]** Plan validation of the NOT VALID FK on `portfolio_trends.metric_name → portfolio_metric_catalog`. Query for existing free-form `metric_name` values, map or add them to the catalog, then run `VALIDATE CONSTRAINT` — dep: pm-backend — DoD: Query shows 0 orphan `metric_name` values in dev, staging and prod, and a follow-up migration or ticket exists for VALIDATE.
- **[medium]** Re-check whether the 100-row cap on portfolio analytics and Reality MyListings is still open, and whether `total_count` is returned in the response. Open or advance a story if not — dep: pm-backend — DoD: Paginated endpoints return `total_count`, or the open gap is logged against a story.
- **[medium]** Add sqlx::test contract smoke tests for each analytics repository method (`get_trends`, `record_trend`, and the comparisons). Cover the `prev==0` `change_pct` branch and the catalog FK on new writes — dep: pm-backend — DoD: Tests are green in CI and are not added to the quarantine registry.
- **[low]** Audit retention and PII for `workflow_automation_logs.trigger_data` and report-execution history. Check whether the false-success fixes in #3972 / #3973 changed what gets logged — dep: pm-security — DoD: Retention policy written in `docs/data/`, or a retention job ticket opened.
- **[low]** Propose an optional product-usage KPI story (announcement read + acknowledge rates, onboarding completion, notification opt-outs) with an event spec of name/trigger/properties/owner, for the next sprint. Do not slot it into the current hardening sprint — dep: pm-scrum-master — DoD: Event spec drafted, or an explicit decision to defer.

## Risks

- **[medium/medium]** Migration 00256 permanently deletes legacy `portfolio_trends` rows. There is no rollback and no verified prod row count. If any of those rows were relied on elsewhere (reports, alerts), history is lost — mitigation: Take a snapshot or export before applying to prod, and record the row count in the PR.
- **[medium/low]** The catalog FK is NOT VALID, so old free-form `metric_name` rows remain unenforced. Dashboards could mix canonical and non-canonical metrics — mitigation: Orphan audit, then `VALIDATE CONSTRAINT`.
- **[medium/medium]** Silent 100-row truncation may still affect portfolio KPI totals and Reality MyListings. Status was not re-verified this run — mitigation: Return `total_count` and paginate; add a test that crosses the cap.
- **[medium/medium]** Workflow and report logs (`trigger_data`) may hold PII with no defined retention. The 2026-12-11 hardening PRs (#3971-#3981) changed workflow-executor behaviour but no retention policy was reviewed — mitigation: Retention and PII audit, then a retention job or TTL.
- **[low/medium]** SSO refactor churn on reality-server routes/sso (PRs #4134-#4139, #4053, #4103, #4104) has no analytics. Auth-funnel metrics (login success, error rate) are not instrumented, so regressions would only show up as support tickets — mitigation: Consider structured auth-outcome logging counters as part of the optional KPI story.

## Open questions

- Has 00254/00255/00256 been applied to staging and prod, and how many legacy `portfolio_trends` rows did 00256 remove?
- Does `migration-prefix-gate.yml` cover duplicate numeric prefixes, and is it a required PR check?
- Is the 100-row cap on portfolio analytics and Reality MyListings still present on dev?
- Is there a defined retention policy for `workflow_automation_logs.trigger_data` and report-execution history?
- What do PRs #4134-#4139 and open PR #4133 change in SSO logging or data handling? They were not inspected this run.

## Decisions needed

- Approve the irreversible 00256 delete for prod, with backup and row-count evidence — owner: pm-backend
- Make the migration-prefix gate a required branch-protection check, if it is not already — owner: pm-devops
- Decide whether the next sprint includes a product-usage analytics instrumentation story — owner: pm-scrum-master

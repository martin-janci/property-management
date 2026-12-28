# pm-data — 2026-12-28

## Summary

Data-plane shipped 2 integrity wins this cycle (PR #4288 — no more silently-swallowed mark-read DB writes on reality-server inquiry-detail; PR #4289 — public agency reads now gated on `status='verified'` so pending/suspended agency rows no longer leak via the public API by-id/by-slug). No KPI / event-tracking stories active in the current hardening-refactor sprint; the main data-adjacent debt is the untouched quarantine burn-down (139 pm-backend rows) and absent coverage of the newly-reconciled authz-fail-closed path (#4291).

## Next actions

- [medium] Add a one-line integration test that proves `GET /api/v1/agencies/{id}` and `GET /api/v1/agencies/by-slug/{slug}` answer 404 for both `pending` and `suspended` agencies (PR #4289 added 3 negative tests via seed_agency_with_status — verify they exercise both status branches and both routes)  _(dep: none, DoD: cargo test -p reality-server agencies_authz_tests confirms 4 passes (verified→200 happy, pending→404, suspended→404, pending-by-slug→404) and those rows exit the quarantine registry if any were listed)_
- [low] Confirm reality-server mark-read-on-view error (#4288) emits a tracing::warn with `inquiry_id` + `user_id` so analytics can count the swallowed-write baseline — observability is the only way to size the latent bug impact before the fix  _(dep: none, DoD: grep confirms tracing::warn in util::errors::db_error carries both ids, or a follow-up adds them)_
- [low] Open a data-quality follow-up for #4292's LLM max_retries cap — when retries exhaust, record the final-attempt failure + its retry_count in a structured log so later aggregation can surface tenant-level retry hotspots  _(dep: pm-backend, DoD: a one-line tracing::warn / metrics::counter emits on exhaustion; dashboards link in docs/api/README.md)_

## Risks

- **medium/high**: The 139 remaining #[ignore]d pm-backend quarantine tests are disproportionately data-layer tests (reports / analytics / compliance / portfolio). At the current zero-rows-per-week cadence (no rows moved since 2026-12-20) the data-plane will enter the 2027-02-19 deadline with every analytics regression suite still gated on registry rows — mitigation: pm-backend allocates one dispatcher slot per cycle to a data-suite batch (analytics_portfolio_success_tests, compliance_wave1b_tests, report_* families) — fix+delete, not deadline-bump
- **low/medium**: PR #4289's visibility-gate fix retroactively 404s any live link to a `pending` or `suspended` agency — if any SEO sitemap or external integration cached these URLs, they'll silently 404 without an audit trail — mitigation: add an `agency_detail_404_reason` counter (status_filter | not_found) so the 404-gate rate is observable; verify no sitemap generator leaked pending agencies

## Open questions

- Is there a metrics dashboard today that would catch a regression in the 404→200 ratio on `/api/v1/agencies/*` after #4289? If not, is this a data-infra follow-up worth filing?

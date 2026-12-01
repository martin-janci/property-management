# pm-backend — 2026-12-01

## Summary

The active sprint (hardening/refactor, started 2026-11-21) has no new feature stories, so the backend work is the modules-under-watch refactors (1 of 6 done) and the release-248 quarantine burn-down (3 of 201 done, 198 left, 190 owned by pm-backend). Today's merged PRs are mostly correctness hardening: they remove false-success paths and tighten the scheduler. #3975 has no test diff, and the sprint tracker does not map #3971-#3981 to any item.

## Next actions

- [high] Add a regression test for #3975, covering the scheduler's Skip missed-tick behavior in build_ticker (backend/servers/api-server/src/services/scheduler/mod.rs, around lines 284-287). A tokio paused-time test would do it. Assert that an overrunning tick yields one catch-up tick, not a burst.
  - DoD: A test merged that fails if MissedTickBehavior::Skip is reverted to the default Burst.
- [high] Audit every caller of the integrations WorkflowExecutor::execute for the new ActionNotImplemented error from send_email and send_notification (crates/integrations/src/workflow_executor.rs:333-387). Confirm production workflows go through api-server's ActionRegistry/EmailService, and that a failing action does not retry forever, leave a run stuck, or silently drop the workflow.
  - DoD: Callers listed. Workflow-run failure handling is verified or fixed. A test covers the error being surfaced.
- [high] Resolve the stalled PR #3288 (vote ballot ownership, 26 days idle). Rebase it and review the authz check. Land it together with the vote.rs decomposition (watch-backend-repositories-vote), the largest repository file at about 103K, so the two do not conflict.
  - DoD: #3288 merged or closed with a reason, and an IDOR/ownership test for ballots is present.
- [medium] Triage dependabot PRs #3443 and #3444 (18 days idle). Rebase them and merge them if backend.yml is green. Check that they do not change the sqlx, axum or tokio versions pinned in the workspace Cargo.toml and CLAUDE.md.
  - DoD: Both PRs merged or closed, and the CLAUDE.md stack table matches Cargo.toml.
- [medium] Update the sprint-status.yaml counters and notes to cover #3971-#3975 and #3981. Say these are hardening PRs, not decompositions, and do not change items_completed.
  - DoD: The tracker notes list these PRs, with no counter changes for them.
- [medium] Move the next quarantine burn-down batch forward. Pick a pm-backend batch of #[ignore]d DB-dependent tests and convert it to the gated Postgres integration lane. Delete the registry rows instead of bumping their due dates.
  - DoD: The pm-backend row count in .github/quarantine/registry.toml is below 190, and the due date (2027-02-19) is unchanged.

## Risks

- **[medium/medium]** #3975 changed the scheduler tick behavior without a test. With Skip, a long-running job pass drops ticks. Jobs that assume a fixed daily or per-minute cadence (the daily prune, signature reminders, auto-unpin) can be delayed or missed, and a future revert would go unnoticed.
  - Mitigation: Add the tick-behavior test. Confirm each job is idempotent and uses its own last-run stamp, as the notified_at comments suggest.
- **[medium/high]** After #3972 and #3973, the integrations executor returns an error for send_email and send_notification where it used to return a false success. Any path that still uses it now fails workflow runs, or loops on retry, instead of looking successful.
  - Mitigation: Audit the callers and the retry and dead-letter handling. Confirm the production path is the api-server ActionRegistry, which #3974 now shares across executions.
- **[low/high]** #3974 shares the ActionRegistry across executions. If any action executor holds per-run mutable state, it could leak between runs or between tenants.
  - Mitigation: Confirm the registry and its executors are stateless and Send+Sync, with no tenant or org data cached in them. Add a concurrent-execution test.
- **[medium/medium]** #3971 blocks blind cross-currency matches in accounting. Cases that used to auto-match now fall to manual review, which may build up a reconciliation backlog. Only the test diff shows the guard, and I did not read the implementation.
  - Mitigation: Make sure unmatched cross-currency items are visible in the UI or an API list, and add a metric or log for them.
- **[medium/high]** The unmerged vote ballot ownership fix (#3288) is a possible authz or IDOR gap that has been open for 26 days. vote.rs is also a decomposition target, so refactor conflicts are likely.
  - Mitigation: Prioritize the review and merge the fix before the vote.rs split.

## Open questions

- I could not verify the #3971, #3974, #3975 or #3981 diffs or the PR statuses. I only read the integrations executor and scheduler build_ticker, and I did not open the other changed files. Do the diffs match the descriptions you gave?
- Does the reality-server SMTP-no-TLS change (#3981) only warn, or should production fail closed when TLS is off? Which environments run without TLS?
- What is the actual authz gap in #3288, and is it already exploitable on dev?
- Which migrations, if any, are in flight this sprint? No schema work appears in the tracker or in today's PR list.
- Should new hardening PRs be tracked as sprint items, such as a 'hardening-fixes' workstream, so that backend churn is visible against sprint goals?

## Decisions needed

- Do we fail closed on SMTP without TLS in production (#3981 currently only warns)? — owner: pm-security
- Should the integrations WorkflowExecutor keep its send_email and send_notification actions at all, or should it be restricted to actions it can really perform? — owner: pm-architect
- Do we merge #3288 first or decompose vote.rs first? — owner: pm-tech-lead


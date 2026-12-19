# pm-tech-lead — 2026-12-19

## Summary

The sprint is the hardening/refactor track: modules-under-watch is 2/6 and the quarantine burn-down is 54/201 (147 rows left, due 2027-02-19). The new architecture concern is that `last_matched_at` in `saved_search_alerts.rs` now serves as both the match watermark and the cadence clock, and the worker has no cross-replica coordination. The 4 unsupervised workers from the 2026-12-16 audit are still the main reliability gap.

## Next actions

1. **[high]** Verify keyset pagination in `find_new_matches` and `enqueue_and_advance_saved_search_to`. The cursor is `published_at` alone, so confirm it orders and compares on a `(published_at, id)` tuple. Add a test for more than `match_limit` rows sharing one timestamp — owner: pm-backend. DoD: a DB-backed test with `match_limit+1` rows at the same `published_at` delivers every row exactly once. If the query uses strict `>` on `published_at` alone, a tie-break fix is merged.
2. **[high]** Land the named follow-up PR that routes the 4 unsupervised loops through `services::spawn_background_worker`: `scheduler_tick`, `push_fanout`, `quiet_hours_drain` and `notification_digest`. Include a `supervised_<worker>_restarts_after_a_panicking_tick` test per worker. Close #4189 using the same test template as #4016 — owner: pm-backend. DoD: all 4 loops are supervised and each has a panic-restart test; the #4016 template is documented and #4189 is closed.
3. **[high]** Add tests for the two DB-error-propagation fixes that merged without them (#4194 platform_admin/audit.rs, #4195 integrations/install.rs). Use the same fault-injection pattern as the supervision template, then re-check that no other handler swallows `sqlx::Error` into an empty or 200 response — owner: pm-backend. DoD: each fix has a regression test that fails on the old code; a grep sweep for swallowed repo errors is recorded.
4. **[medium]** Resolve the watermark race and the dual meaning of `last_matched_at`. Either stamp the Drained-path advance with the query's snapshot timestamp (or a DB `now()` inside the same transaction) instead of worker-side `Utc::now()`, or add a separate `last_run_at` column for cadence. Also document single-instance versus multi-replica behavior for the worker — owner: pm-backend. DoD: an ADR or code comment states the chosen semantics; either a migration plus test exists, or the single-replica assumption is recorded.
5. **[medium]** Continue the `sso/mod.rs` decomposition with the named next seam, `sso/pm_client.rs`, and then `sso/mobile.rs`. This is where the SSO hardening churn lands. Defer new SSO features until the seam is cut — owner: pm-backend. DoD: `mod.rs` is under the 250 LoC DoD threshold (it was 899 non-blank LoC on 2026-12-16) with `just verify` green.
6. **[low]** Triage the `PortfolioListPage.tsx` (253 churn) and `for-agents/page.tsx` (232 churn) hotspots. Decide whether to extract components or leave them. Coordinate with the Phase 1.5 reality-web review — owner: pm-frontend. DoD: a decision is recorded for each file, either a decomposition item or an explicit no-action note.

## Risks

- **[P:medium / I:high]** Saved-search alert pagination may still lose or duplicate matches. The cursor is `published_at` only; rows that tie at the boundary timestamp, or exceed `match_limit` at one timestamp, could be skipped. The Drained path also advances the watermark to worker-side `Utc::now()` — a listing published with a timestamp earlier than `now()` but committed after the scan would be missed. Mitigation: use a `(published_at, id)` tuple cursor; take the Drained watermark from the DB snapshot or the max captured timestamp; add tie and late-commit tests.
- **[P:medium / I:high]** Four long-running workers (`scheduler_tick`, `push_fanout`, `quiet_hours_drain`, `notification_digest`) are still unsupervised. A single panic silently stops scheduling, push or digest delivery for the life of the process. Mitigation: ship the named supervision PR; add worker-liveness metrics or heartbeat alerts.
- **[P:medium / I:medium]** Several fixes in this batch merged without tests: two DB-error-propagation fixes and the heavy slice of review-finding fixes. Untested fixes can regress silently, and the quarantine lane already holds 147 `#[ignore]`d tests, so CI cannot be assumed to cover the DB-dependent paths. Mitigation: require a regression test with every fix PR; prioritize quarantine rows that cover touched paths (alerts, SSO, saved searches) in the burn-down.
- **[P:low / I:medium]** The saved-search worker holds a global-read RLS connection for the whole run while `self.repo` enqueue calls use other pool connections. It also does not look leader-elected, so multiple replicas could enqueue duplicate alerts. Mitigation: take an advisory lock per pass or per search, or add a unique key on `(search_id, listing_id)` in `search_alert_queue`; confirm pool sizing.
- **[P:medium / I:medium]** The release-248 quarantine deadline of 2027-02-19 is about 9 weeks out with 147 rows (all pm-backend) and no per-week burn rate or lane plan visible. The NFR baselining workstream is parked. Mitigation: set a weekly burn target (~16 rows/week); group rows into a few gated Postgres CI lanes, as #4130 did; re-slot the NFR baseline, or at least observability for the workers, once capacity frees up.

## Open questions

- Does `find_new_matches` order and compare on `published_at` alone or on a `(published_at, id)` tuple? Does it use strict `>`?
- Does reality-server run as a single replica, or several? Is there any leader election or unique constraint on `search_alert_queue` to stop duplicate alert enqueues?
- What do the two DB-error-propagation fixes and the saved-search pagination fix change, and which tests were deferred?
- What are the current status and owner of #4189 (the #4016 worker-supervision contract test template), and has its quarantine SLA actually lapsed?
- Is `architecture.md` still consistent with the shipped worker, supervision and RLS global-read model?

## Decisions needed

- Choose the saved-search cursor and watermark semantics: a tuple cursor, a DB-snapshot watermark, and whether cadence gets its own column apart from `last_matched_at` — owner: pm-backend (pm-tech-lead to approve the ADR).
- State the worker deployment model (single-instance, or advisory-lock/leader-elected) for all background workers, including saved_search_alerts — owner: pm-tech-lead with pm-devops.
- Adopt a rule that bug-fix PRs, DB-error-propagation fixes in particular, ship with a regression test, or record the explicit exception — owner: pm-tech-lead with pm-scrum-master.

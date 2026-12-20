# pm-backend — 2026-12-20

## Summary

Active sprint is the hardening/refactor track in `current_sprint:` (started 2026-11-21). Backend work splits across Track 1 (modules under watch — financial.rs, lease.rs, llm_document.rs, sso/mod.rs post-#4213) and Track 2 (quarantine burn-down, 142 live rows, all owned by pm-backend, deadline 2027-02-19). The main open risk is the saved-search keyset matcher in reality-server: PRs #4215/#4217/#4228 are entangled, and the current worker's watermark can drop tie-timestamp matches.

## Sprint alignment

- Aligned with Track 2: #4212 de-quarantined three tests; #4208 and #4223 added regression tests for DB-error propagation (#4194/#4195).
- Partly aligned with Track 1: #4213 split the SSO module (decomposition seam); #4209 supervises background workers (resilience).
- Not named in sprint-status.yaml: #4214 (saved-search cadence/watermark split), #4215 (keyset matcher — stalled), #4217 (follow-up), #4227 (board vote member id). Track 3 (mobile-native) remains re-scoped out.

## Top risks

1. **Saved-search tie-timestamp alert loss (#4217).** `classify_batch` advances to the newest captured `published_at` when a batch fills the cap; listings sharing a timestamp at the batch boundary are never alerted. The fix (#4215) is stalled behind the #4228 non-mechanical conflict.
2. **#4215 non-mechanical conflict.** Blocks the above fix. A rushed rebase could reintroduce the earlier bug where watermark was set to `now()` instead of a captured boundary.
3. **Board vote wrong member id (#4227).** Governance correctness, likely tenant-scoping gap. Draft PR, no regression test yet.
4. **No cross-replica coord on #4209 workers.** Supervisor runs 4 workers but there's no visible advisory lock or leader election; duplicate work or missed heartbeats possible if reality-server runs >1 replica.
5. **Quarantine deadline 2027-02-19.** 142 rows remain, burn rate ~3-10/week. CI age gate trips once deadline passes.

## Next actions

1. Resolve the non-mechanical conflict in #4228 and land #4215 — matcher orders+pages on the (published_at, id) tuple; watermark persists both fields. **DoD:** `#[sqlx::test]` with >match_limit listings at identical `published_at` verifies all alerted exactly once; #4217 closed. — priority: high · owner: pm-backend
2. Review #4227 before it leaves draft — voter identity derived from authenticated membership, cross-member regression test, decide on data-repair for votes already recorded with wrong id. — priority: high · dep: pm-security
3. Add `pg_advisory_lock` or `FOR UPDATE SKIP LOCKED` around the saved-search worker's `run_once`, OR enforce single-replica deploy constraint for reality-server. — priority: medium · dep: pm-devops
4. Add #4214, #4215/#4217, #4227 and #4209 to `sprint-status.yaml` `development_status`, and fix the 5 stale registry rows (#4145). — priority: medium · dep: pm-scrum-master
5. Keep the quarantine burn-down moving at ~142 rows / 60 days. Prioritise `needs-postgres` DB tests, same style as #4212. — priority: medium · owner: pm-backend

## Decisions needed

- Pagination fix shape for #4215: composite `(published_at, id)` tuple keyset vs monotonic sequence column. — owner: pm-tech-lead / pm-backend
- Bug-fix PRs outside Tracks 1-2 — in scope for this sprint or get a tracked item? — owner: pm-scrum-master
- Single-replica deploy constraint vs advisory-lock leader election for background workers. — owner: pm-devops / pm-backend

## Open questions

- What is the nature of the non-mechanical conflict in #4228? Schema/watermark-column change, or logic conflict with #4214?
- Is reality-server deployed as single-replica in every environment?
- Did #4227 touch persisted vote rows? Does it need a data fix for mis-attributed votes?
- Why are #4214/#4215/#4227 absent from `sprint-status.yaml`? Is non-hardening bug-fix tracking happening elsewhere?
- Does live quarantine census (142) reflect #4212's de-quarantine of 3, or is it pending #4145 registry cleanup?

# pm-qa — 2026-12-04

## Summary

The 16-PR merge window exposed two QA gaps that reached main: PR #3985 shipped 54 security/correctness fixes with only 19 new tests (≈0.35 tests/fix) across 100 files, and PR #3794 landed with a duplicate migration version 00252 plus fire-and-forget report/automation workers (follow-up #3996). Both point at missing pre-merge CI lints, and both are addressable with low-cost gates.

## Next actions

- [high] Add a CI migration-version uniqueness lint — grep `backend/migrations/` for duplicate four-digit version prefixes and fail backend.yml. Prevents the #3996 dup 00252 class from reaching main again — owner: pm-qa (dep: pm-devops) — DoD: backend.yml fails on a deliberate collision in a test branch; existing migrations audited for lurking collisions.
- [high] Author a worker-supervision contract test template for background tasks (panic surfaces as log + metric + optional restart) and require it for every new worker route — opened against the #3794 report/automation workers first — owner: pm-qa — DoD: template committed under `backend/tests/supervisor_contract.rs`; #3794 workers pass the test.
- [medium] Publish a weekly quarantine burn-down slice plan (target ≈17 rows/wk) for pm-backend 190 / pm-devops 6 / pm-security 2 rows ahead of the 2027-02-19 deadline — owner: pm-qa — DoD: slice plan committed to `.research/management/` with per-week batch + owner.
- [medium] Produce a fix-to-test map for PR #3985 (54 fixes / 19 tests across 100 files): list each fix's regression test or justify its absence — owner: pm-qa — DoD: map lands in `.research/management/`; future multi-fix batch PRs gated on a per-fix test checklist.
- [low] Add a mobile-rn parity test for the #3994 biome lint gate — introduce a deliberate warn in a CI fixture and assert the pipeline fails — owner: pm-qa — DoD: fixture PR shows red CI; gate verified.
- [low] Verify the RLS release-on-error test shipped with #4010 (voice webhook) covers the panic path, not only Err returns — add a `#[should_panic]` variant if missing — owner: pm-qa — DoD: test asserts RLS is released on both panic and Err.

## Risks

- #3985 fix-to-test ratio ≈0.35 — 35 fixes shipped without a regression test; next refactor of the same hotspots could silently re-regress (high / medium) — mitigation: fix-to-test map + per-fix checklist on future multi-fix batches.
- Duplicate migration version 00252 reached main (#3996) — no pre-merge check catches migration version collisions (medium / high) — mitigation: ship the CI uniqueness lint as a required check.
- #3994 biome lint flip to error has no acceptance test — a silent regress to warn-only would bypass the gate (medium / medium) — mitigation: mobile-rn parity test.
- Quarantine registry 198 rows with 77 days left — required pace ≈17 rows/wk vs current ≈1.9/wk (high / medium) — mitigation: weekly slice plan + bulk-conversion of the 190 pm-backend Postgres-required rows to a gated integration lane.

## Open questions

- Does PR #4006 include the migration-uniqueness lint or only fix the duplicate? If only the fix, the lint is still pending.
- Which of the 54 #3985 fixes have no regression test? Need an area-level breakdown before producing the fix-to-test map.
- Are the 190 pm-backend quarantine rows all `requires Postgres test DB` or is there a sub-batch of "flaky time/network" that needs a different lane?
- Did any of the 16 merged PRs this window introduce new background workers that still need the supervisor contract retrofit?

## Decisions needed

- Adopt the CI migration-uniqueness lint as a required check — owner: pm-devops
- Make worker supervision a merge-gate for any new background worker route — owner: pm-tech-lead

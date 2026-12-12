# pm-qa — 2026-12-12

> Rotation slot idx 3 (next: pm-devops @ idx 4). Synthesized by the Phase 1.6 orchestrator from Phase 1 inputs + existing artifacts (Task tool not available in this cloud session; scope-limited static analysis per skill contract).

## Summary

This cycle landed a mobile-RN test-gap burn-down (sync components #4063, AnnouncementDetailScreen #4047, vitest 5 bump #4054 unlocking both) plus the fix-to-test map for PR #3985 (#4058) and the quarantine weekly slice plan (#4057). The two biggest QA risks that remain are (a) the 35/52 untested P1 fixes from PR #3985 — clustered on authz/auth/money — and (b) the quarantine burn-down's mathematically-insufficient nominal cadence against a 69-day deadline, with W1 starting 2026-12-12.

## Next actions

| # | Action | Priority | Dependency | Definition of done |
|---|---|---|---|---|
| 1 | Back-fill the 35 P1 regression tests catalogued in `docs/validation/fix-to-test-map-pr-3985.md` (authz → payments → OAuth → auth → accounting clusters, one PR each) | high | none | Covered-fraction from the map moves from 15/52 toward 52/52; each P1 cluster has a dedicated regression test file on dev |
| 2 | Launch W1 of the 2026-12-04 quarantine weekly slice plan — 6 pm-devops self-gated + 2 pm-security RLS rows as whole-suite PRs | high | pm-devops + pm-security capacity | By 2026-12-19 the W1 batch is open-to-merge; registry.toml snapshot drops from 189 by W1 slice size |
| 3 | Smoke dev base CI after #4052 (00252 repair runbook) lands — observe one green backend.yml + frontend.yml + mobile-native.yml on dev | high | UNRESOLVED:pm-backend 00252 repair merged | Dev base shows three green runs in a row; approved-queue rebases resume |
| 4 | Add a parameterized scanConsumer contract test iterating every QR payload type: `unhandled` status + no persist + error buzz when the optional consumer dep is absent | medium | none | Test file exists under `frontend/apps/mobile/src/screens/scanner/`; parameterized `it.each` covers every payload-type variant |
| 5 | Dispose `pm-qa-confirm-non-kmp-medium-confidence-2026-11-09` (opened 2026-11-09, no movement) — either confirm the non-KMP claim with a sign-off or escalate as blocked | medium | none | Ticket closed with sign-off, OR escalated to pm-scrum-master with explicit blocker |
| 6 | Close or escalate `pm-qa-worker-supervision-contract-test-2026-12-04` (#4016 landed) — verify the contract test the PR added is actually running on CI and delete the follow-up item if yes | medium | none | CI job surface confirmed; action-list item marked done or re-scoped |

## Risks

| Risk | P | I | Mitigation |
|---|---|---|---|
| 35/52 P1 fixes from PR #3985 have no regression test — authz/auth/money clusters especially | med | high | Execute the P1 back-fill one cluster per PR; add a coverage ratchet to backend.yml so a hot-path fix without a regression test cannot merge |
| Quarantine cadence (17/wk nominal vs 198 rows across 10 weeks) under-shoots the 2027-02-19 deadline by ~28 rows | high | med | Track W1 actuals; if under-delivery, exercise the plan's documented fallback (hold 17/wk + re-triage ~28 slips) rather than slip the deadline silently |
| Dev base CI red at merge time (PR #4063 flagged this explicitly) masks real regressions | high | high | Block further approved-queue rebases until one green dev run post-#4052; add a PR-body check that fails when a hot-path PR reports 'dev base red' |
| scanConsumer false-success class bug can re-regress silently with new QR payload types (NFC credential flow is next) | med | med | Add a parameterized contract test over every payload-type variant; re-run on every new payload-type addition |
| Mobile-native QA coverage stays stub-level while track 3 is blocked on cloud-runner egress — four KMP review items waiting | med | med | Decide rescope-vs-unblock-date in-cycle; QA can't test what doesn't build |

## Open questions

- Is the `coverage.json` note `"checker's orphan_epics [79,7a,80] contradicted by known shipped screens — matcher artifact, not queued"` still accurate, or should screens-check be re-run to reconcile?
- When does PR #4052 (00252 duplicate-migration repair runbook) merge? The dev-base-green gate depends on it.
- Is the W1 quarantine batch owner formally pm-qa (coordinator per #4057) or does pm-devops/pm-security own their own slices directly?

## Decisions needed

- Adopt a hot-path test-coverage ratchet on backend.yml (fail a PR that touches security/auth/billing without a regression-test file delta) — owner: pm-tech-lead
- Formal quarantine-cadence surge adoption: approve 18–24/wk target W4–W10 OR activate the 17/wk-with-re-triage fallback — owner: pm-scrum-master
- Track-3 rescope-vs-unblock-date decision ahead of next sprint planning — owner: pm-scrum-master

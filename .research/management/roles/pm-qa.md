# pm-qa — 2026-12-24

<sub>Role run: 2026-12-24T04:13:12Z</sub>

## Focus

Verify regression-test coverage of the 7 merged PRs, drive screen-map drift to zero, and confirm #4261 draft advances the pm-backend quarantine burn-down.

## Findings

- All 7 merged PRs in this window carry tests: #4252 IG3 account-enum guard; #4253 SSO decomposition behavior-preserving + submodule unit tests; #4257 / #4258 mobile regression tests (widget rollback, top-level ErrorBoundary render); #4259 base-URL slash/whitespace edge tests; #4260 re-land kept #4246 serialized-enqueue coverage.
- 4 screen-map drift items remain unmerged (#4231 / #4232 / #4233 / #4248); only #4256 (for the earlier PR #4230 sync) landed this window — drift backlog is **not** shrinking on net.
- Release-248 quarantine: counter unchanged at 62/201 (139 open live census, all pm-backend); no quarantine row deleted by the 7 merges; #4261 draft to de-quarantine `rls_smoke_tests` is the one in-flight burn-down lever this cycle.
- No new test-gap items minted this run (0 added); dispatcher retry-remint carried `test-gap-pr-3900-no-regression-test` retry2 — still unresolved, needs pickup before 2/2 failure.
- Mobile-RN test-gap burn-down (post #4063/#4047) continues as a parallel axis; not yet a tracked workstream per 2026-12-12 triage disposition.

## Next actions

- **high** — Review and un-draft #4261 to land the rls_smoke_tests de-quarantine (first pm-backend row delete in ~15 days). — dep: none
- **medium** — Clear the 4 open screen-map-drift items (#4231 / #4232 / #4233 / #4248) in one batch PR. — dep: none
- **medium** — Progress `test-gap-pr-3900-no-regression-test` retry2 (portal webhook base-URL regression) before 2/2 failure. — dep: none
- **medium** — Continue P1 regression back-fill from `docs/validation/fix-to-test-map-pr-3985.md` (35 catalogued, still in-progress). — dep: none
- **low** — Open a coverage-tracking row for mobile-RN test-gap burn-down with owner + DoD, or close the axis per 2026-12-12 triage. — dep: none

## Risks

- Quarantine deadline (2027-02-19) with 139 open rows and no deletions in this window — pace below required 2.4/day. — probability: medium, impact: high. Mitigation: prioritize #4261 merge this cycle; batch next 10–20 pg-dependent rows into the gated lane.

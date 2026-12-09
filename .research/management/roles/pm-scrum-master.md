# pm-scrum-master — 2026-12-09

## Summary

No PRs merged since last run. Backend CI on `dev` is red (cargo-deny advisories in #4026 plus a duplicate migration 00252 in #3996), and three overlapping open PRs (#4027, #4028, #4030) plus the large #4029 are all aimed at it. `coverage.json` is 49/49 done (no partial or not-started stories), so planning falls back to the hardening sprint in `sprint-status.yaml`. Run `scan` locally for a full gap re-rank.

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog (the prior delivery sprint is closed)
- Epics done: 6 / 6

## Shipped since last run

- (nothing merged)

## Blockers

- **Backend CI / merge pipeline on dev (#4026, #3996)** — cargo-deny advisories (serde_json, yanked pin-project-lite) and duplicate migration version 00252 make backend checks red on all PRs; three fix PRs are open and none has merged. Owner: pm-devops.
- **mobile-native-backlog workstream (4 items)** — Cloud-runner KMP builds are unavailable (#2652, #2966). Owner: pm-devops.

## Next actions

1. **[high]** Pick one CI-unblock PR (#4028 covers both the advisories and migration 252; #4027 and #4030 overlap it), merge it, and close the others as superseded — owner pm-devops. DoD: backend.yml and cargo-deny are green on `dev`, #4026 and #3996 are closed, and the duplicate PRs are closed with a link to the winner.
2. **[high]** Rebase #4029 (rounds 18-37 unfinished features) onto the fixed `dev` and check that it doesn't add another migration number that collides with 00252 — owner pm-backend. DoD: #4029 CI is green, migration numbering is unique, and the diff is split or reviewed in slices.
3. **[medium]** Resume the release-248 quarantine burn-down for the 190 pm-backend rows by adding a gated Postgres integration-test lane, then delete the rows it covers — owner pm-devops. DoD: registry.toml row count falls below 198, with a lane PR merged.
4. **[medium]** Start the domain-seam split of the oversized modules under watch (`sso.rs`, `financial.rs`, `lease.rs`, `llm_document.rs`), beginning with `sso.rs`, which has the most security hardening churn — owner pm-tech-lead. DoD: one module is decomposed with its tests green, and the sprint counter is updated.
5. **[medium]** Add a CI guard (migration-number uniqueness check) so the 00252 collision can't recur — owner pm-devops. DoD: a workflow step fails on duplicate migration prefixes, and the check is verified on a deliberate collision.
6. **[low]** Re-check the KMP cloud-runner blockers (#2652, #2966) and decide whether to unblock the 4 mobile-native items — owner pm-devops. DoD: either the issues are resolved and the items move to ready-for-dev, or the deferral is recorded.

## Risks

- **[P:high / I:medium]** Several overlapping CI-fix PRs (#4027, #4028, #4030) could merge in sequence and double-apply the migration rename or the dependency pins. Mitigation: merge exactly one PR and close the rest, and check the migrations directory for unique prefixes afterwards.
- **[P:high / I:high]** The merge pipeline stays blocked because cargo-deny is red on every backend PR, so no feature PRs land. Mitigation: prioritise the advisory bump (serde_json, pin-project-lite) and, if needed, add a time-boxed deny.toml exception.
- **[P:medium / I:high]** #4029 bundles rounds 18-37 into one large PR, which makes review hard and the blast radius large. Mitigation: split the PR or review it by slice, and require green CI plus migration-uniqueness before merging.
- **[P:medium / I:high]** The 198-row quarantine registry reaches its 2027-02-19 deadline and quarantine-age-gate then fails CI. Mitigation: keep burn-down velocity and don't bump `due` dates.
- **[P:high / I:low]** Mobile-native (KMP) work stays blocked on the cloud-runner egress issues (#2652, #2966). Mitigation: pm-devops to unblock or formally defer.

## Open questions

- Which of #4027, #4028 and #4030 is the intended winner? The CI status of each wasn't visible because GraphQL is blocked in this session.
- Does #4029 add or renumber any migrations that conflict with the 00252 fix?
- Is the delivery sprint's `sprint_status: done` (closed 2026-11-21) still the right frame, given that `coverage.json` shows no remaining gaps?
- Have any quarantine rows been burned down since 2026-11-28? The counters (198 rows, 3 completed) look stale.
- Has the `epics_done / epics_total` count changed? Only the six epics in the `epics:` block were counted.

## Decisions needed

- Choose the single canonical CI-unblock PR and close the duplicates — owner: pm-devops.
- Decide whether to split #4029 or merge it whole after rebase — owner: pm-tech-lead.
- Decide whether to allow a temporary cargo-deny ignore if the advisory bump can't land cleanly — owner: pm-security.

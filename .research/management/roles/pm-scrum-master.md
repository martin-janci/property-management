# pm-scrum-master — 2026-12-01

## Summary

Active sprint is the Hardening & Refactor track (started 2026-11-21): the delivery sprint and all 49 coverage.json stories are done, so there are no coverage gaps to rank. Today's 13 merged PRs are code-review/test-gap hardening and one refactor. None of them decomposes a watch module or burns down a quarantine row, so the sprint counters don't move (modules 1/6, quarantine 3/201). The mobile-native track is still blocked.

## Shipped since last run

- #3969 FaultTimeline rating render guard (ppt-web)
- #3970 payment-match failures logged (ppt-web)
- #3971 confirm_match cross-currency guard (api-core accounting)
- #3972 workflow send_email no false success
- #3973 workflow send_notification no false success
- #3974 ActionRegistry shared across workflow executions
- #3975 scheduler skips missed ticks instead of bursting
- #3976 mobile NFC rejects expired/revoked credentials
- #3977 ppt-web 401 interceptor rejects with ApiError
- #3978 mobile faults reporter and messages empty-preview localized
- #3979 person-months screen-map reconciled with PR #3950
- #3980 mobile App.tsx refactor: NavButton and MoreMenu extracted
- #3981 reality-server warns on SMTP without TLS

## Sprint progress

- Sprint: Hardening & Refactor - Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Epics: 1/3

## Blockers

- **workstream mobile-native-backlog (4 items: CreateListingScreen stub, InquiriesResponse contract, Ktor HttpTimeout, SSO error body)** (owner: pm-devops) — Cloud-runner KMP builds are egress-blocked (#2652, #2966). Nothing is claimable until that is fixed.
- **Stalled non-draft PRs: #3288 vote ballots ownership, #3276 manager actions hidden from residents, #3272 lease edit/renew/terminate, #3262 budgets wire (all 26-27d); #2559 and #2555 (123d); #3444 and #3443 dependabot (18d)** (owner: pm-tech-lead) — No review or merge movement for more than 7 days. #3288 is a security-relevant ownership fix. #3444 is a jsonwebtoken auth dependency bump.

## Next actions

- [high] Triage and merge or close the stalled security PRs: #3288 (vote ballot ownership), #3276 (manager actions visible to residents) and #3444 (jsonwebtoken bump)
  - DoD: Each PR is merged or closed with a reason, and any rebase needed is done
- [high] Decompose the next watch module. Sequence per the triage doc: vote.rs (~103K) first, then sso/financial/lease/llm_document, one module per PR. Churn on workflow_executor.rs (104, first sighting) belongs in the same triage.
  - DoD: One module split along a domain seam with a behavior-preserving re-export and green just verify. modules-under-watch.items_completed goes 1->2.
- [high] Continue the quarantine burn-down: convert the pm-backend 'requires Postgres' rows to a gated integration lane and delete their rows. Start the 2 pm-security rows, which are ready-for-dev.
  - DoD: Registry row count drops below 198 and sprint-status counters are updated
- [medium] Review and land the open PRs #3982 and #3983 (ppt-web hardcoded-string i18n, both draft) and #3962 (epic-14 gap audit round 17, non-draft)
  - DoD: The two drafts are marked ready and merged, or closed. #3962 is reviewed.
- [medium] Reconcile sprint-status.yaml. Add a note that the #3980 App.tsx refactor is outside the 6 tracked modules. Decide whether App.tsx and NavButton.tsx churn (140 and 84, 3rd run seen) needs a follow-up decomposition item.
  - DoD: sprint-status.yaml notes updated and a decision recorded on whether to add a mobile App.tsx watch item
- [medium] Unblock KMP cloud builds (#2652, #2966) or declare the mobile-native track out of cloud scope for this sprint
  - DoD: Either a KMP build runs in the cloud runner, or the track is parked in sprint-status with a rationale

## Risks

- **[high/medium]** Stale non-draft PRs (#2559 and #2555 at 123d; #3288, #3276, #3272, #3262 at 26-27d) drift further from dev. Security-relevant fixes stay unshipped and rebases get costly.
  - Mitigation: Bulk triage: rebase and merge, or close and re-slice
- **[high/high]** Quarantine deadline 2027-02-19: 198 rows remain with about 80 days left. The burn-down rate so far is 3 rows in 10 days, and the CI age gate fails once a due date passes.
  - Mitigation: Set a weekly row-burn target, batch the Postgres-lane conversion, and decide early whether to bump due
- **[medium/medium]** Workflow executor churn: workflow_executor.rs scored 104 and 4 workflow fixes (#3972-#3974) landed in one day. The stub-actions-report-success pattern may exist in other actions.
  - Mitigation: Audit the remaining workflow actions for no-op success paths and add regression tests
- **[medium/low]** Mobile App.tsx stays a hotspot for the third run despite the #3980 extraction.
  - Mitigation: Watch next run's churn. If it stays high, add a watch item.
- **[high/medium]** Mobile-native track is blocked indefinitely, so 0 of 4 items can move.
  - Mitigation: pm-devops owns the egress fix, or the track is parked

## Open questions

- Is #3962 (epic-14 gap audit round 17) expected to be merged, given coverage.json shows all 49 stories done and no partial or not-started gaps?
- Do #2559 (UC-ACC-05.8 PAY by square) and #2555 (UC-ACC-05.17 invoice lifecycle), open 123 days, still matter, or should they be closed and re-sliced?
- Did the sprint-status.yaml counters get updated after the 2026-11-29 reports decomposition? Everything today looks consistent with 1/6.
- Should the mobile App.tsx and workflow_executor.rs hotspots be formal watch items, given the module list is fixed at 6?
- coverage.json lists only 49 stories, all done. Is a fresh scan needed for full gap-driven planning?

## Decisions needed

- Add mobile App.tsx and workflow_executor.rs as watch items (items_total 6->8), or keep the list at 6 - owner: pm-tech-lead
- Close the PRs stalled for 100+ days (#2559, #2555) and re-slice the work, or revive them - owner: pm-scrum-master with pm-backend
- Park the mobile-native track for this sprint or fund the KMP egress fix - owner: pm-devops


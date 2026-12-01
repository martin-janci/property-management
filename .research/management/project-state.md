# Project state — 2026-12-01

## Exec summary

Active sprint is the Hardening & Refactor track (started 2026-11-21): the delivery sprint and all 49 coverage.json stories are done, so there are no coverage gaps to rank. Today's 13 merged PRs are code-review/test-gap hardening and one refactor. None of them decomposes a watch module or burns down a quarantine row, so the sprint counters don't move (modules 1/6, quarantine 3/201). The mobile-native track is still blocked.

## Sprint progress

- Sprint: Hardening & Refactor - Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Epics: 1/3 done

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

## What's next (top 5)

- [high] Triage and merge or close the stalled security PRs: #3288 (vote ballot ownership), #3276 (manager actions visible to residents) and #3444 (jsonwebtoken bump) — owner: pm-security
- [high] Decompose the next watch module. Sequence per the triage doc: vote.rs (~103K) first, then sso/financial/lease/llm_document, one module per PR. Churn on workflow_executor.rs (104, first sighting) belongs in the same triage. — owner: pm-backend
- [high] Continue the quarantine burn-down: convert the pm-backend 'requires Postgres' rows to a gated integration lane and delete their rows. Start the 2 pm-security rows, which are ready-for-dev. — owner: pm-backend
- [medium] Review and land the open PRs #3982 and #3983 (ppt-web hardcoded-string i18n, both draft) and #3962 (epic-14 gap audit round 17, non-draft) — owner: pm-frontend
- [medium] Reconcile sprint-status.yaml. Add a note that the #3980 App.tsx refactor is outside the 6 tracked modules. Decide whether App.tsx and NavButton.tsx churn (140 and 84, 3rd run seen) needs a follow-up decomposition item. — owner: pm-tech-lead

## Blockers

- **workstream mobile-native-backlog (4 items: CreateListingScreen stub, InquiriesResponse contract, Ktor HttpTimeout, SSO error body)** (owner: pm-devops) — Cloud-runner KMP builds are egress-blocked (#2652, #2966). Nothing is claimable until that is fixed.
- **Stalled non-draft PRs: #3288 vote ballots ownership, #3276 manager actions hidden from residents, #3272 lease edit/renew/terminate, #3262 budgets wire (all 26-27d); #2559 and #2555 (123d); #3444 and #3443 dependabot (18d)** (owner: pm-tech-lead) — No review or merge movement for more than 7 days. #3288 is a security-relevant ownership fix. #3444 is a jsonwebtoken auth dependency bump.

## Role focus today

- pm-scrum-master (always-on)
- pm-backend (rotation index 1)

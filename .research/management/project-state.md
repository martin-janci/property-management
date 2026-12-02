# Project state — 2026-12-02

## Exec summary

The Hardening & Refactor sprint (started 2026-11-21) saw its first real watch-module decomposition today: #3988 split `vote.rs` into submodules — the first `modules-under-watch` movement this sprint (counter 1/6 pending reconciliation). The other 5 merged PRs are hardening, i18n, test-gap, and CI-script work. 8 open PRs await review or merge; 5 dependabot bumps have stalled 12-19 days (new to tracking this run). The mobile-native track remains structurally blocked by #2652/#2966 (cloud-runner KMP).

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Workstreams: modules-under-watch in-progress (1/6 before #3988; #3988 is the first completed decomposition); quarantine burn-down in-progress (3/201, due 2027-02-19); mobile-native blocked (0/4)
- Epics: 1/3 done (pm-scrum-master reading)

## Shipped since last run

- #3982 anglicize residual Slovak JSDoc example in documents UI (ppt-web)
- #3983 Czech translation of registry rules save toasts, with regression guard (ppt-web i18n)
- #3984 scheduler Skip missed-tick regression test (api-server)
- #3986 sprint-status note: #3980 mobile App.tsx refactor is outside the 6 watch modules
- #3988 split `vote.rs` repository into submodules (backend/crates/db) — first watch-module decomposition this sprint
- #3989 lock in `voice_webhooks` post-split test detection (CI script)

## What's next (top 5)

- [high] Review & merge #3990 (jsonwebtoken 10→11, rebased #3444), #3995 (reality-server alert worker supervision), #3994 (mobile biome lint gate back to error) — owner: pm-security
- [high] Split or review #3985 (30 expert reviews, 54 fixes) in chunks; resolve #3288 and #3276 in the same pass — owner: pm-security
- [high] Continue watch-module decomposition (sso / financial / lease / llm_document — one module per PR); treat `workflow_executor.rs` churn in the same triage — owner: pm-backend
- [medium] Merge #3991 (reality-portal inquiry IDOR tests → gated Po lane); continue quarantine burn-down from the 2 ready-for-dev pm-security rows — owner: pm-backend
- [medium] Reconcile sprint-status.yaml: record #3988 against `modules-under-watch`; merge doc PRs #3987 / #3992 / #3993; decide batch/close policy for Expo 58 + vitest 5 bumps — owner: pm-tech-lead

## Blockers

- **workstream mobile-native-backlog (4 items: CreateListingScreen stub, InquiriesResponse contract, Ktor HttpTimeout, SSO error body)** (owner: pm-devops) — Cloud-runner KMP builds unavailable (#2652, #2966). Nothing claimable until that is fixed.
- **PR #3985 batch (54 fixes across 30 reviews)** (owner: pm-security) — Too large for a single review pass; risks conflicts with #3988 and other open PRs. Needs split or dedicated security review.
- **Stalled dependabot PRs #3446, #3447, #3448, #3449, #3634** (owner: pm-tech-lead) — Idle 12-19 days. #3446/#3448/#3449 are expo 57→58 bumps that should batch with the SDK upgrade; #3447 is vitest 4→5 major; #3634 is kotlinx-serialization minor. New to tracking this run.
- **Stalled security PRs #3288 (vote ballot ownership), #3276 (manager actions hidden from residents)** (owner: pm-security) — No movement since 2026-12-01. #3444 superseded by rebased #3990.

## Role focus today

- pm-scrum-master (always): delivery synthesis
- pm-frontend (rotating, idx 2): FE health + vitest 5 risk + #3714/#3715 draft promotion

## Per-role one-liners

- **pm-frontend:** maintenance/hygiene phase — i18n parity (#3983 pattern), screen-map drift (#3993), vitest 4→5 major bump (#3447) spans 4 apps and needs dedicated PR. Open action: promote/close drafts #3714 + #3715 (retry 1 after prior failure).

# pm-scrum-master

<sub>Last ran: 2026-11-30</sub>

## Summary

31 PRs merged on `dev` since the last routine run (#3926 → #3968 range; #3972 still open in draft). Overwhelmingly dispatcher-driven `code-review-*` and `pm-*` hardening PRs — no story-id or epic-id merged this run. Three issues closed (#3940 readiness-error sanitation, #3941 helpcenter i18n stalled-PR, #3963 cargo-deny advisory ignore). Sprint counters flat: `modules-under-watch` 0/6, `release-248-quarantine-burndown` still 3/201, `mobile-native-backlog` still 0/4 (blocked on #2652/#2966).

## Next actions

- **[high]** Split `routes/listings.rs` (625 LoC churn, runs_seen=1 last run) and `services/notification.rs` (508 LoC, runs_seen=2) with regression tests — see backlog items `refactor-listings-rs-hotspot` and `refactor-notification-rs-hotspot`. — dep: none — DoD: each file under ~800 LoC, behavior unchanged, existing tests pass.
- **[high]** Decompose one `modules-under-watch` candidate (`routes/financial.rs` or `reports/mod.rs`) to tick the counter 0→1/6. — dep: none — DoD: `modules-under-watch` counter increments; characterization tests land before refactor.
- **[high]** Unblock KMP + swagger-ui cloud-runner egress (#2652, #2966) — unblocks `mobile-native-backlog` 0/4. — dep: pm-devops — DoD: at least one KMP backlog item claimable in cloud.
- **[medium]** Burn down `release-248-quarantine` — need ~17 rows/week to hit 0 by 2027-02-19; currently 3/201. — dep: pm-backend — DoD: new rows merged + counter advances.
- **[medium]** Address draft PR surge (11 open drafts, 5 opened in the last 2h by the dispatcher) — ensure the dispatcher is resolving to ready-for-review within the 24h window. — dep: none — DoD: 0 drafts older than 24h with reviewer verdict=changes.

## Risks

- **high/high** — Dispatcher pipeline dominates `dev` throughput (29 of 31 merged PRs this run were dispatcher-driven); feature work is starved while review-follow-ups churn. _mitigation:_ reserve explicit sprint capacity for one feature per week and gate against dispatcher-only days.
- **medium/high** — `routes/listings.rs` and `services/notification.rs` both churning in review-fix loops without being split; next round of edits will fight merge conflicts. _mitigation:_ promote the two `refactor-*-hotspot` backlog rows to plans (both score 1–2 — still below Phase 3 threshold); split preemptively when scored ≥3.
- **medium/medium** — `release-248-quarantine-burndown` at 3/201 with 81 days to deadline — current pace well below 17 rows/week. _mitigation:_ dedicated burn-down session or reclassify rows.

## Open questions

- Is draft-PR flood (5 drafts in 2h) a dispatcher claim-storm, or a legitimate find rate from the rotating reviewer? Check `.research/management/assignments.json` claim history.
- Should the two `refactor-*-hotspot` rows score-bump to ≥3 after this run's `repeated-churn` on `App.tsx`? They're currently stuck below the Phase 3 threshold even though the review-fix traffic keeps hitting them.

## Decisions needed

- Adopt a hard file-size ceiling (800 LoC) with a refactor-first rule for hot files before more follow-ups land — owner: tech-lead
- Dispatcher capacity cap when review-follow-up rate exceeds feature-merge rate — owner: dispatcher owner / pm

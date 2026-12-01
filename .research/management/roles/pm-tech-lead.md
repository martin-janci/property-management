# pm-tech-lead

<sub>Last ran: 2026-11-30</sub>

## Summary

Sprint goal (modules-under-watch + release-248 burn-down + mobile-native backlog) is stalled at 0/6 + 3/201 + 0/4. Structural debt accumulating on three fronts: two mid-tier hot files (`routes/listings.rs` 625 LoC churn, `services/notification.rs` 508 LoC churn) being iteratively patched instead of split; the KMP cloud-runner block (#2652 + #2966) continues to zero out mobile-native throughput; and the dispatcher is now generating a draft-PR backlog (5 drafts in last 2h) that risks saturating the review buffer. No new feature code landed since the last routine run — all 31 merges were `code-review-*` or `pm-*` process work.

## Next actions

- **[high]** Promote `refactor-listings-rs-hotspot` and `refactor-notification-rs-hotspot` to score ≥3 so Phase 3 picks them up — both are being iteratively touched by dispatcher follow-ups without a decomposition plan. — dep: none — DoD: both backlog rows have an approved split plan with the module seam identified (per-surface routes for listings; delivery/retention/preferences for notification).
- **[high]** Define a "watch module graduation" process: a module leaves `modules-under-watch` when (a) size <800 LoC AND (b) a characterization test suite exists AND (c) churn runs_seen resets to 0 over the next 14 days. Ratify the rule or counter never ticks. — dep: pm-scrum-master — DoD: documented in `docs/git-workflow.md` or `.research/management/decisions.md`.
- **[medium]** Draft-PR surge audit: 11 drafts open, 5 in last 2h. Confirm these are legitimate dispatcher auto-opens awaiting reviewer verdicts, not stuck in a verdict=changes loop that silently retries. — dep: dispatcher owner — DoD: each draft has a scheduled next action (merge, convert-to-ready, or close).
- **[medium]** Decide whether `mobile/App.tsx` churn (3 touches this run, runs_seen=3 now) is content-driven (voice assistant + QR scan + i18n sweep landed together) or structural; if structural, add to `modules-under-watch`. — dep: none — DoD: either marked as content churn and excluded, or added to the watch list.

## Risks

- **high/high** — Dispatcher review-fix loop on 3-digit-LoC files without a decomposition commitment creates compounding merge-conflict risk across the next 2–3 sprint weeks. _mitigation:_ promote the hotspot-refactor plans, gate dispatcher claims on files that already have an unresolved review-fix.
- **medium/high** — KMP cloud-runner outage (#2652, #2966) keeps 4 mobile-native backlog items structurally unclaimable, now spanning 90+ days. Every week without a cloud-runner fix extends the lag visible to users on Reality Portal mobile. _mitigation:_ escalate to pm-devops owner for a date commitment.
- **medium/medium** — Buffer saturation: action-list.json has 55 open items vs the 36-slot target. Dispatcher won't starve, but the ranker's top-N is swamped by stale pm-scrum-master duplicates (5 of the top 5 are variants of "unblock KMP cloud runner"). _mitigation:_ dedupe/stem-collapse during the next scan.
- **low/medium** — `mobile/App.tsx` is now `runs_seen=3`; if the next sprint goal requires more mobile feature work, this file will need boundaries. _mitigation:_ keep watching; promote to watch list only if runs_seen≥4.

## Open questions

- Should the 55-item action-list get a dedupe pass this run, or is that the next `scan` run's job?
- Is there a planned date for KMP cloud-runner restoration, or should `mobile-native-backlog` be re-scoped as "awaiting runner" and no longer count against sprint velocity?

## Decisions needed

- File-size ceiling + refactor-first rule for hot files — owner: tech-lead (long-pending; carried from 2026-11-20)
- Draft-PR TTL: when a dispatcher draft hasn't moved in 24h, is it auto-closed, converted, or escalated? — owner: dispatcher owner

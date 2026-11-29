# pm-scrum-master — 2026-11-29

## Summary

Hardening & Refactor sprint (started 2026-11-21) is in week 2. **33 PRs (#3891–#3925) merged** since the last run, mostly `code-review-*`, `churn-hotspot-*`, `pm-*` and security fixes. Sprint counters have not moved from the 2026-11-28 mapping: modules-under-watch 0/6, quarantine burn-down 3/201 (registry at 198 rows), mobile-native 0/4 (blocked). The delivery sprint closed 2026-11-21 with all 13 epics done.

## Shipped since last run

- 33 PRs merged (#3891–#3925), grouped from titles.
- **#3911** `gh-issue-3909`: nil-id notification-group retention enforced, constant cohort metric fixed.
- **#3900** `fix(api-server)`: fail-closed `API_BASE_URL` guard for portal webhook URL.
- **#3891 / #3892 / #3893**: listings.rs db-error leak sanitation + i18n fixes.
- ~28 remaining code-review-*, churn-hotspot-*, pm-* process/hardening PRs.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- **Epics done:** 13 / 13

## Blockers

- mobile-native-backlog (0/4) — Cloud-runner KMP builds unavailable (#2652 egress, #2966). Owner: pm-devops.
- PRs #2555 and #2559 (July 2026 ACC features) — Stalled for months with no owner decision. Owner: pm-product.
- Dependabot PRs #3443, #3444, #3446–#3449, #3634 — Open and unmerged across multiple runs. Owner: pm-devops.

## Next actions (top 6)

1. **high** — Decompose one watch module per PR, starting with `routes/financial.rs` or `reports/mod.rs`, then `vote.rs`. (pm-tech-lead)
2. **high** — Split `routes/listings.rs` (625 churn, new hotspot) and `services/notification.rs` (508 churn, runs_seen=2) with regression tests. (pm-backend)
3. **high** — Burn down quarantine: gated integration lane for `#[ignore]` tests. ~17 rows/week to hit 0 by 2027-02-19. (pm-backend)
4. **high** — Land machine-readable quarantine burn-down series from `registry.toml`, appended daily. (pm-devops)
5. **high** — Unblock KMP cloud-runner builds (#2652, #2966); pair each mobile-native stub with a jvmTest contract test. (pm-devops)
6. **medium** — Stabilize `AuthContext.tsx` in mobile (210 churn, runs_seen=2); triage 22 open PRs. (pm-frontend)

## Risks

- **high × high** — Dispatcher PR volume mostly reactive review/security; decomposition and burn-down counters stay flat.
- **medium × high** — Quarantine deadline 2027-02-19 slipping → age gate fails CI for all PRs.
- **high × medium** — Repeated hotspot churn in listings.rs, notification.rs, AuthContext.tsx indicates review-fix loops on unsplit modules.
- **high × medium** — Mobile-native backlog stays blocked.
- **medium × medium** — Sprint-status counters may lag merged PRs; most of #3891–#3925 unverified against modules/registry.

## Decisions needed

- Close or revive stalled PRs #2555 and #2559 — owner: pm-product.
- Decide whether to cap reactive dispatcher PRs so decomposition and quarantine work gets guaranteed throughput — owner: pm-tech-lead.
- Approve the dated quarantine burn-down series format and location — owner: pm-devops.

_Always-on Scrum Master pass._

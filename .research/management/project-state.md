# Project state — 2026-12-28

## Executive summary

PPT delivery stays in the hardening/refactor sprint (Track 1 modules-under-watch at 2/6; Track 2 release-248 quarantine burn-down at 62/201; Track 3 mobile-native backlog rescoped-out). The day shipped 8 PRs — all code-review / churn hardening fixes landed by the dispatcher on 2026-12-27 (RLS Drop-fallback coverage, reality-server mark-read-on-view error surfacing, public agency visibility gate, host-resolution deadline overflow saturation, TenantExtractor fail-closed, LLM max_retries cap, workflow_executor + RlsConnection characterization tests). Phase 1.5 surfaced one new finding: api-core dead authz middleware (~900 LoC with zero route callers).

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch + release-248 Quarantine Burn-down
- Track 1 (modules under watch): 2/6 (unchanged — reports/mod.rs + vote.rs decomposed; sso/financial/lease/llm_document outstanding)
- Track 2 (quarantine burn-down): 62/201 (unchanged since 2026-12-20; 139 pm-backend rows remain; deadline 2027-02-19)
- Track 3 (mobile-native): rescoped-out 2026-12-12

## Shipped since last run

- #4286 RlsConnection Drop fallback coverage (test-only)
- #4288 reality-server mark-read-on-view DB error surfaced
- #4289 public agency reads gated on verified status
- #4290 host-resolution cache deadline overflow saturation
- #4291 TenantExtractor fails closed on role-lookup DB error
- #4292 LLM max_retries honoring boundaries
- #4293 RlsConnection release() pool-leak characterization
- #4294 workflow_executor retry + dispatch characterization

## What's next (top 5 actions)

1. **[high]** Land the named SSO `sso/pm_client.rs` seam extraction (PKCE + token helpers) — owner: pm-backend. Unblocks Track 1 → 3/6.
2. **[high]** Resume Track 2 quarantine burn-down cadence — 0 rows moved in 8 days — owner: pm-backend. ≥17 rows/week keeps 2027-02-19 realistic.
3. **[medium]** Decide api-core dead authz middleware disposition (delete or wire ≥1 real route) — owner: pm-tech-lead. ~900 LoC of security-sensitive framework with zero callers.
4. **[medium]** Reconcile stalled dependabot + backend-CI-unblock cluster (≥14d old PRs) — owner: pm-devops.
5. **[medium]** Resolve #4287 follow-up for the closed-unmerged PR #4215 (saved-search keyset) — owner: pm-tech-lead.

## Blockers

- Track 3 mobile-native backlog: rescoped-out pending operator cloud-runner KMP egress unblock. Items parked, not dropped. Owner: pm-devops (open fresh infra issue).

## Role focus today

- pm-scrum-master (always-on) + pm-data (daily rotation)

## Per-role notes

- **pm-scrum-master**: 8 PRs merged, 0 counters moved on Track 1 / Track 2. Dead api-core authz framework surfaced as this cycle's named decision.
- **pm-data**: Two integrity wins (#4288 swallowed mark-read, #4289 pending/suspended agency visibility). Data-plane quarantine burn-down stalled; most remaining 139 pm-backend rows are data-layer tests (analytics / reports / compliance).

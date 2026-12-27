# pm-scrum-master — 2026-12-27

## Headline

7 PRs merged on `dev` since 2026-12-25 (no 2026-12-26 routine run — 47h lag, under 48h floor). Two converged slices: **RLS pool-safety** (#4285 + #4282, both landed as code-review-finding implementations) and **mobile widgets hardening** (#4277/#4278/#4279/#4280, closes the Dec-24 mobile-rn review slice). Delivery pace is healthy; one stall worth attention (#4215).

## Sprint snapshot

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down.
- **Epics done:** 13/13 (coverage scope unchanged).
- **Modules-under-watch:** **3/6** (sso + vote + reports done). No Track-1 decomposition merged this run; #4283 was a surface fix inside `llm.rs`.
- **Quarantine burn-down:** 62/201 (counter unchanged). #4261 is the in-flight burn-down lever; still under SLA.
- **Mobile-native (KMP) track:** parked (0/4).

## Shipped since last run

7 PRs: #4277, #4278, #4279, #4280, #4282, #4283, #4285.

- **Security:** #4285 (api-core RLS extractor release hardening), #4282 (tenant-config SYSTEM context bleed hardening).
- **Mobile widgets:** #4277 (remove unregisters native), #4278 (per-widget refresh isolation), #4279 (locale-complete labels), #4280 (configureWidget rollback unregister).
- **Integration retry:** #4283 (llm.rs honors max_retries).

## Open PR surface

- **#4261** — `pm-scrum-master-quarantine-batch-burn-pg-integration-lane`: de-quarantine `rls_smoke_tests` into the gated RLS lane. Day 4 of review, under SLA. Watch.
- **#4215** — `pm-tech-lead-verify-saved-search-keyset-pagination`: **STALLED**. Open 8 days (since 2026-12-19). Only reviews are the author (COMMENTED, 2026-12-19) and copilot-pull-request-reviewer bot (COMMENTED, 2026-12-19). No `reviewDecision`. Fires `stalled-review-pr-4215` signal this run. Action-list: `pm-scrum-master-un-stall-4215-keyset-saved-search-2026-12-27`.

## New issues

- **#4284** — `branch-guard.sh` substring-matches `master` and blocks force-push of `pm-scrum-master-*` feature branches. Labeled `bug + infra`; owner pm-devops. Low blast radius.
- **#4281** — dispatcher retry-remint ghost duplicates recur (#2153 regression) — sibling-id fixes evade dev-truth guards. Labeled `follow-up + blocked`. Needs dispatcher-side triage.

## Next actions

- [medium] Un-stall #4215 (request human review or merge-if-bot-approved). Owner: pm-scrum-master.
- [high] Burn down quarantine in batches (continue #4261 review). Owner: pm-backend.
- [medium] Start next Track-1 decomposition. Owner: pm-backend.

## Blockers

Same as 2026-12-25: KMP egress (#4263) and #4144 merge conflict (#4269).

## Observations

- Mobile-widgets code is stabilizing: WidgetBridge.ts hotspot counter stays at `runs_seen=1` this run (churn 50 LoC, below the top-3 threshold). Expect to drop off hotspot_history by 2027-01-01.
- The RLS pool-safety line of work is converging well — the pattern is: db-crate primitives harden first, then api-core extractors mirror the discipline, then handler-level SYSTEM-context paths. Only the Drop-path fallback remains under-exercised.

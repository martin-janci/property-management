# Project State — 2026-12-25

<sub>Last regenerated: 2026-12-25T04:10:02Z by routine · role focus today: pm-devops, pm-scrum-master</sub>

## Exec summary

Delivery scope (13 epics / 49 coverage stories) remains fully closed. The Hardening & Refactor sprint continues at steady cadence: 6 PRs merged since the 2026-12-24 brief, dominated by the `cargo-deny` unblock (#4275 bumps `ammonia` 4.2.5 → 4.2.7 for RUSTSEC-2026-0716, closes issue #4264) and a batch of four reality-web screen-map drift reconciliations (#4271/#4272/#4273/#4274 clear the four `screen-map-drift-pr-423*/4248` items that have been outstanding since 2026-12-22). PR #4262 lands the i18n `scripts/i18n/locale-sync.mjs` helper that collapses the six-locale co-change churn pattern into a single parity-safe command. Modules-under-watch counter stays at **3/6** this run (no new Track-1 decomposition merged); quarantine burn-down stays at **62/201** (139 open). Open PR surface: PR #4270 draft (pm-backend WorkflowExecutor retry hardening) plus 7 dependabot bundles.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down.
- **Epics:** 13/13 done (coverage scope).
- **Modules-under-watch:** **3/6** (reports + vote + sso done; financial / lease_abstraction / llm_document remain).
- **Quarantine burn-down:** 62/201 (139 open, all pm-backend; counter unchanged; pace ≈2/day vs required ≈2.4/day → trajectory risk against 2027-02-19 deadline — same as 2026-12-24).
- **Mobile-native (KMP):** parked (0/4; follow-up issue #4263 open with owner `pm-devops` and target `2027-Q1`).
- **DevOps signal today (role rotation):** `cargo-deny` nightly hitting `dev` triggered issue #4264 and PR #4275 — the backend merge pipeline was blocked on ammonia@4.2.5 XSS advisory for several hours before the lockfile bump cleared it. See *DevOps focus* below.

## Shipped since last run (2026-12-24 → 2026-12-25)

- 6 PRs merged on `dev` (#4262, #4271–#4275):
  - **Security / CI unblock:** #4275 `cargo-deny` ammonia 4.2.5 → 4.2.7 bump (RUSTSEC-2026-0716 XSS; closes #4264). Was blocking every backend PR's cargo-deny check (observed on #4261 and #4270).
  - **Churn refactor:** #4262 i18n `scripts/i18n/locale-sync.mjs` helper — collapses the six-ppt-web-locale co-change pattern into one parity-safe command. Resolves `refactor-i18n-locale-rollout-churn-ppt-web` (open since 2026-12-22, score 3).
  - **Screen-map drift sync batch:** #4271/#4272/#4273/#4274 reconcile `docs/screens/reality/for-agents.md`, `realtor-listings-edit.md`, `price-map.md`, `saved-searches.md` against reality-web PRs #4231/#4232/#4233/#4248 respectively. Clears the four outstanding drift items flagged 2026-12-22.

## What's next — top 5

1. **Burn down quarantine in batches** — move Postgres-dependent suites into the pg-integration lane; PR #4261 draft remains the first in-flight burn-down lever (`rls_smoke_tests`). Only item with a hard CI-failing date (2027-02-19). — owner: pm-backend
2. **Start next Track-1 decomposition** — bring one of `financial.rs` / `lease_abstraction.rs` / `llm_document.rs` under 250 LoC threshold (mirror the SSO carve). Track-1 counter 3/6 → 4/6. — owner: pm-backend
3. **Un-draft #4270** — the WorkflowExecutor terminal-error retry hardening is in draft since 2026-12-24 (18h). Low rebase hazard, worth clearing before dependabot queue runs stack up. — owner: pm-backend
4. **Rebase stalled #4144** (portfolio-analytics pagination). Quarantined 2026-12-17, SLA expired → issue #4269 filed 2026-12-24 as the clean-slate retry hook. — owner: pm-data
5. **Review the dependabot queue** — 7 open dependabot PRs (cargo-minor-patch, npm-minor-patch×2, kotlin×2, ktor, gradle, compose). Close the 5 superseded ones; the two leaf duplicates (#4266 closed-unmerged, #4166 closed-unmerged) have already been cleaned up. — owner: pm-devops

## Blockers

- **Mobile-native (KMP) track** — parked (rescoped-out 2026-12-12; follow-up issue #4263 opened 2026-12-24 as Track-3 re-entry gate). Operator-only infra unblock needed (`dl.google.com` egress or `ppt-bridge` MCP). owner: pm-devops, target: 2027-Q1
- **#4144** — merge conflict with `dev`; approved 12-16; now surfaced as issue #4269 after quarantine SLA. owner: pm-data

## Role focus today

- **pm-devops** (role rotation idx 4): cargo-deny nightly became a hard blocker on `dev` — the ammonia advisory fired on PR #4261 and PR #4270 before #4275 cleared it. Recommendation: wire cargo-deny into the dependabot bundling path so a new advisory produces an auto-opened lockfile-bump PR instead of surfacing only via the nightly job (see *Risk R-devops-2026-12-25*). Dependabot bundle queue needs a weekly triage cadence; today's queue has 7 open bundles touching cargo / npm / kotlin / ktor / gradle / compose — all green on their own CI run, waiting on manager merge.
- **pm-scrum-master** (always-on): converged the four reality-web screen-map drifts (#4231/#4232/#4233/#4248) through the dispatcher's fast-path PRs #4271–#4274. Sprint pace on screen-map drift is now one batch-close per pair of routine runs; sustainable.

## Coverage upkeep

- `coverage.json` regenerated `generated=2026-12-25T04:10:02Z` (upkeep mode — no story structural changes).
- Rotating epic index: 8 → 9 (of 13 distinct epics). Epic re-checked this run inherits unchanged story evidence (no merged PR this run matched an epic story-id keyword).
- scan_kind stays `upkeep`; authoritative rebuild requires `/ppt-project-management scan` on demand (not from the cloud routine).

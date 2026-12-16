# PPT Project State — 2026-12-16

<sub>Generated: 2026-12-16T04:05:00Z. Canonical sources: `sprint-status.yaml`, `coverage.json`, `action-list.json`.</sub>

## Executive summary

Steady 6-PR hardening cycle. Third SSO seam carved — #4139 extracted the callback-persistence error mapping into `sso/errors.rs`, following #4053 (roles) and #4124 (sessions). #4137 colocated the pending-session tests beside `sso/sessions.rs`, addressing the test-file churn flagged on 2026-12-15. #4138 fixed+deleted two MFA pm-security quarantine rows (not `due`-bumped). #4136 added a per-IP cap for pending SSO sessions (DoS resistance). #4135 extended the typed-400 sweep to `lease_abstraction.rs` (financial.rs / llm_document.rs already compliant). #4134 locked in a reality-server regression against the cross-user draft/inquiry read pattern. Modules-under-watch counter re-measured post-#4139 (2026-12-16): `sso/mod.rs` is **1340 total lines / 899 code LoC** — far above the 250 LoC DoD, so #4139 does **not** close the decomposition. Counter stays **2/6**; next seam named below (extract the PM OIDC provider-client helpers → `sso/pm_client.rs`).

## Sprint progress

- **Active sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down (Track 3 KMP rescoped-out 2026-12-12).
- **Tracks completed:** 0/2 active · Track-3 formally rescoped-out 2026-12-12.
- **Modules-under-watch:** 2/6 (sso has FOUR seam carves now — roles.rs #4053 + cookies.rs #4064 + sessions.rs #4124 + errors.rs #4139 — counter STAYS 2/6: `sso/mod.rs` re-measured on HEAD 2026-12-16 at **1340 total lines / 899 code LoC**, well above the 250 LoC DoD, so the module is not yet decomposed). Next seam: extract PM OIDC provider-client helpers (PKCE + exchange_code_for_tokens + get_user_info + introspect_pm_token) → `sso/pm_client.rs`; follow-on: mobile-token-exchange flow → `sso/mobile.rs`. Remaining modules: sso / financial / lease / llm_document.
- **Quarantine burn-down:** registry.toml needs re-count after #4138 (2 pm-security rows fixed+deleted). Prior count (2026-12-14): 159 open rows (pm-backend 157 / pm-security 2 / pm-devops 0).

## Shipped since last run (6 PRs)

- **#4139** refactor(reality-server): extract SSO callback-persistence error mapping into `sso/errors.rs` (3rd seam)
- **#4138** pm-security: de-quarantine 2 MFA security-boundary tests (fix+delete)
- **#4137** refactor(reality-server): colocate pending-session tests beside `sso/sessions.rs`
- **#4136** pm-security: per-IP cap for pending SSO sessions (sso/sessions.rs DoS sweep)
- **#4135** pm-security typed-400 sweep: lease_abstraction DB-error paths (financial/llm_document already compliant)
- **#4134** pm-security: reality-server cross-user draft/inquiry read regression

## What's next (top 5, from pm-scrum-master)

1. [high] **Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share of the backlog, and backend security PRs cannot compile.** — owner: pm-scrum-master (dep: none)
2. [high] **Decide whether #4139 closes the sso/mod.rs decomposition. Re-measure mod.rs LoC (366 before this run; threshold below 250). If still >= 250, name the next seam; if below, move mod…** — owner: pm-scrum-master (dep: none)
3. [high] **Dispatch the 4 stalled dependabot bumps (~32d) + still-open #4116/#4110 through the 2-min auto-approve gate, same cadence as the past week's #4113/#4114/#4109 re-lands** — owner: pm-scrum-master (dep: none)
4. [high] **Rebase & merge the approved PR queue now that cargo-deny is green on dev (#4013 quarantine burn-down, #4016 worker-supervision contract test); #4000/#4010/#4015 already landed** — owner: pm-scrum-master (dep: pm-backend)
5. [high] **Reconcile sprint-status.yaml: flip quarantine-burndown-pm-security from ready-for-dev to done if registry.toml shows 0 pm-security rows after #4138, and re-count pm-backend rows (…** — owner: pm-scrum-master (dep: none)

## Blockers

- **Modules-under-watch counter (sso/mod.rs):** RESOLVED this run — four seam carves have landed (roles #4053, cookies #4064, sessions #4124, callback errors #4139); mod.rs re-measured on HEAD at 1340 total / 899 code LoC (above the 250 DoD), so the counter correctly stays 2/6 and the next seam (`sso/pm_client.rs`) is named. Not a blocker; tracked as in-progress Track-1 work — owner: pm-backend
- **Migration-collision retry cluster (#4006/#4018/#4019/#4024/#4025):** five carbon-copy PRs, 7–12 days old. One must be chosen as canonical and the rest closed — owner: pm-backend
- **Legacy stale PRs #2555/#2559 (invoice / pay-by-square):** last reported at 139 days old on 2026-12-15, no close-or-push decision yet — owner: pm-scrum-master

## Role focus today

**pm-scrum-master, pm-data**

- **pm-scrum-master:** Reconcile sprint-status.yaml quarantine rows against registry.toml after #4138; decide whether #4139 closes the sso/mod.rs decomposition (re-measure LoC); review-or-split open PR #4133; pick next watch-module seam target (lease_abstraction.rs is the fresh churn hotspot).
- **pm-data:** Nail down the irreversible-00256 delete evidence (prod row count + backup/export note), plan `VALIDATE CONSTRAINT` for the NOT-VALID catalog FK, re-check the 100-row pagination cap status, add sqlx::test contract smoke tests for analytics repositories.

## Coverage

49 stories, all **done** across 13 epics. Scan kind: upkeep (2026-12-16). Epic rechecked this cycle: **epic-6** (coverage_cursor advanced 2 → 3).

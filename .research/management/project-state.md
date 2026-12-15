# PPT Project State — 2026-12-15

<sub>Generated: 2026-12-15T04:05:00Z. Canonical sources: `sprint-status.yaml`, `coverage.json`, `action-list.json`.</sub>

## Executive summary

Steady 14-PR hardening cycle. Quarantine drift from the previous run now reconciled end-to-end (#4119 counter sync + #4120 weekly cadence cron + #4123 cadence-doc align). A SECOND SSO decomposition seam landed — #4124 extracted the pending-session store into `sso/sessions.rs` (now tracked as a Track-1 sub-file); the modules-under-watch counter stays 2/6 until `sso/mod.rs` itself (still 366 LoC) is split. Worker-supervision pattern extended to syndication drain (#4129). Issue #4075 closed via #4127 (record_trend FK → typed 400). PR #4132 added a dispute-draft crossuser-leak regression (per-user namespace) — flagged for broader audit to other draft entities in the pm-security brief.

## Sprint progress

- **Active sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down (Track 3 KMP rescoped-out 2026-12-12).
- **Tracks completed:** 0/2 active · Track-3 formally rescoped-out 2026-12-12.
- **Modules-under-watch:** 2/6 (sso has TWO seam carves — roles.rs #4053 + sessions.rs #4124 — counter stays 2/6 until `sso/mod.rs` drops below 250 LoC). Remaining: sso / financial / lease / llm_document.
- **Quarantine burn-down:** registry.toml = 159 open rows (pm-backend 157 / pm-security 2 / pm-devops 0). PR #4130 (de-quarantine announcement tests into CI pg lane) may lower the pm-backend pole further once the next cadence cron runs.

## Shipped since last run (14 PRs)

- **#4119** reconcile quarantine counter to live registry
- **#4120** weekly quarantine cadence cron
- **#4121** rotate research-land silent-drop alert to Telegram digest
- **#4122** dedup SSO no-leak body assertion
- **#4123** reconcile quarantine cadence doc with registry
- **#4124** extract pending SSO session store bounds into `sso/sessions.rs` (2nd seam)
- **#4125** sanitize SSO mobile/exchange/sync PM-call errors
- **#4126** record 2026-12-14 open-PR aging snapshot
- **#4127** sanitize `record_trend` FK error — typed 400 (closes #4075)
- **#4128** push-subtree CODEOWNERS entry retry2
- **#4129** supervise syndication drain worker
- **#4130** de-quarantine announcement tests into CI pg lane
- **#4131** record sso/tests.rs test-dedup seam in Track-1 notes
- **#4132** namespace dispute draft per user (crossuser-leak regression)

## What's next (top 5, from pm-scrum-master)

1. [high] **Shepherd the THIRD sso.rs seam carve (SSO callback-persistence seam, now that #4124 carved pending-session storage and #4053 carved role-mapping — mod.rs itself must be reduced be…** — owner: pm-scrum-master (dep: none)
2. [high] **Verify PR #4130's de-quarantined announcement tests lower the registry row count accordingly (registry.toml should drop N announcement rows) and re-run check-quarantine-age.py --s…** — owner: pm-scrum-master (dep: none)
3. [medium] **Close out the 'mark the two mobile-native disposition action-list items done' row now that track-3 is formally rescoped-out (#4100 2026-12-12) AND the follow-up pm-devops fresh-cl…** — owner: pm-scrum-master (dep: none)
4. [high] **Dispatch the 4 stalled dependabot bumps (~32d) + still-open #4116/#4110 through the 2-min auto-approve gate, same cadence as the past week's #4113/#4114/#4109 re-lands** — owner: pm-scrum-master (dep: none)
5. [medium] **Watch migration-collision retry cluster (#4006/#4018/#4019/#4024/#4025, 7–12d, carbon-copies) — pick one canonical PR, close the other four pointing at it; schedule the CI duplica…** — owner: pm-scrum-master (dep: none)

## Blockers

- **sso.rs third-seam decomposition** — Two seam carves landed (#4053 roles, #4124 sessions) but `sso/mod.rs` itself still 366 LoC with no planned next-seam PR; counter stays 2/6. Owner: pm-backend.
- **Migration-collision retry cluster (#4006/#4018/#4019/#4024/#4025)** — 5 carbon-copy PRs 7–12 days old; one must be picked as canonical, four closed as duplicates. Owner: pm-backend.
- **Legacy stale PRs #2555/#2559 (invoice / pay-by-square, 139d)** — need an explicit close or next-sprint push. Owner: pm-scrum-master.

## Role focus today

**pm-scrum-master, pm-security**

- **pm-scrum-master:** Set up the 3rd SSO seam (mod.rs split), triage the 5-PR migration-collision cluster, dispatch 4 stalled dependabot bumps + #4116/#4110, audit fire-and-forget workers now that #4129 landed the supervision pattern.
- **pm-security:** Audit `sso/sessions.rs` (new 280 LoC from #4124) for per-tenant pending-session bounds + eviction correctness; extend the dispute-draft crossuser-leak audit (#4132) to other draft entities (vote/lease/announcement/inquiry drafts); sweep remaining PM-call sanitize surfaces outside SSO (financial / lease / llm_document).

## Coverage

49 stories, all **done** across 13 epics. Scan kind: upkeep (2026-12-15). Epic rechecked this cycle: **epic-10b** (coverage_cursor advanced 1 → 2).

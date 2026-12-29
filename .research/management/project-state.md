# Project state — 2026-12-29

## Executive summary

Hardening-refactor sprint moved. 15 PRs merged since last run (14 by martin-janci, 1 landing dependabot stalled-review auto-fix). Track 1 modules-under-watch ticks **2/6 → 3/6**: PR #4299 + #4309 deleted the dead api-core authz + feature_guard middleware (~900 LoC), closing the 2026-12-28 "wire-or-delete" decision. Track 2 quarantine burn-down **unchanged at 62/201** — 9 days without movement, deadline 2027-02-19 slipping; next week needs ≥17 rows cleared to hit the cadence. Track 3 (mobile-native) still rescoped-out on cloud-runner KMP egress. Phase 1.5 surfaces a bug finding this run: PR #4302 narrowed the `money_cell` f64-removal to xlsx report exports, leaving three AutomationEngine event-emit sites (`financial.rs:1385` PAYMENT_RECEIVED, `scheduler/mod.rs:1277` PAYMENT_OVERDUE, `automation_engine.rs:1519` internal total) still round-tripping money through `.to_string().parse::<f64>().unwrap_or(0.0)` — same failure mode, parallel code path.

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch + release-248 Quarantine Burn-down
- Track 1 (modules under watch): **3/6** (+1 — api-core authz middleware deleted)
- Track 2 (quarantine burn-down): 62/201 (unchanged since 2026-12-20; 139 pm-backend rows remain; deadline 2027-02-19 is 52 days away)
- Track 3 (mobile-native): rescoped-out 2026-12-12

## Shipped since last run

- #4295 pm-data assert by-slug suspended agency returns 404 (agencies 404 matrix)
- #4297 move PKCE helpers into sso/pm_client.rs seam (reality-server SSO decomposition)
- #4298 reality-server mark-read-on-view warn with inquiry_id + user_id (#4288 follow-up)
- #4299 delete dead api-core authz middleware (scrum-master decision from 2026-12-28)
- #4300 evict malformed FCM tokens
- #4301 api-core announcement roles legacy membership
- #4302 export financial reports with exact decimal money, not f64 (xlsx scope)
- #4303 clamp unbounded list ?limit before SQL LIMIT
- #4304 surface unit-ledger DB errors
- #4305 enforce platform.signup_enabled in register handler
- #4306 propagate DB errors from report-export row-count estimate
- #4307 fail closed on data-residency audit chain check
- #4308 bump actions/github-script 7 → 9 (stalled-review-pr-4165 auto-fix landing)
- #4309 delete dead feature_guard middleware (code-review landing)
- #4310 clamp marketplace list limit at MAX_LIST_LIMIT

## Open fronts

- AutomationEngine event-payload money precision (3 live sites still f64) — new high-priority action, pm-backend
- SSO seam decomposition — #4297 moved PKCE; next seam move still owed on sso/mod.rs
- Quarantine burn-down cadence — resume or escalate by 2026-12-31
- PR #4245 stalled 7d — pm-tech-lead nudge owed

## Role rotation

- pm-integration ran today (next_index 7 → 0 — rotation wraps)
- Coverage upkeep epic rotation: idx 11 (epic-8a critical notifications) — last_checked bumped to 2026-12-29; epic-8a-2 evidence augmented with #4300 FCM eviction landing. Next idx 12 (final epic in distinct set).

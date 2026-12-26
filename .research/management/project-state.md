# Project State — 2026-12-26

<sub>Last regenerated: 2026-12-26T04:15:07Z by routine · role focus today: pm-security, pm-scrum-master</sub>

## Exec summary

Delivery scope (13 epics / 49 coverage stories) remains fully closed. The Hardening & Refactor sprint ran at steady cadence overnight: 3 PRs merged (the mobile-rn widgets fix trio #4277/#4278/#4279) close out the WidgetBridge instability pocket surfaced in the 2026-12-24 brief. Plus the previously-missed #4270 (integrations WorkflowExecutor retry hardening) merged just after the prior brief wrote. Modules-under-watch stays at 3/6 (financial / lease / llm_document outstanding — note the correct filename is `repositories/lease.rs`, not `lease_abstraction.rs`). Quarantine burn-down unchanged at 62/201 (139 open) — pace of ≈1.8/day since 11-21 vs the ≈2.5/day needed to hit 2027-02-19; this run surfaces the quarantine deadline risk as pm-scrum-master's top item. Phase 1.5 rotating expert review (segment: api-handlers) found two stub list endpoints in `integrations/install.rs` (`list_portal_connections`, `list_portal_inquiries`) that return `Ok(Json(Vec::new()))` while being registered on real routes; pm-security corroborated and widened: the companion POST webhook receiver in `webhook/portal.rs` HMAC-verifies but never checks `connection_id` and discards the body.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done (coverage scope)
- **Modules-under-watch:** **3/6** (reports, vote, sso done; financial / lease / llm_document remain — note sprint-status.yaml still names the SSO watch module via the pre-carve path)
- **Quarantine burn-down:** 62/201 (139 open; counter unchanged; pace ≈1.8/day vs required ≈2.5/day → **trajectory risk against 2027-02-19 deadline**)
- **Mobile-native (KMP):** parked (0/4; follow-up issue #4263 open; target `2027-Q1`)
- **Security signal today (role rotation):** `/integrations/organizations/{org_id}/portals` + `/integrations/portal-inquiries` stub handlers, and `/integrations/webhooks/portal/{connection_id}` ignores its path id — need an unmount or 501 until persistence lands (pm-security High-1/2).

## Shipped since last run (2026-12-25 → 2026-12-26)

- **Mobile widget instability pocket closed** — PR #4277 (unregister before JS-config delete), #4278 (per-widget try/catch around `updateAllWidgets`), #4279 (i18n of quick-action + announcement labels) all merged 2026-12-25T16:35Z. Resolves `code-review-mobile-rn-widget-remove-no-rollback`, `code-review-mobile-rn-widgets-native-halt`, `code-review-mobile-rn-widgets-i18n-labels`. The umbrella `churn-mobile-widgets-widgetbridge` backlog item is left open for one more cycle — the file is still a top-3 source-file hotspot this run.
- **(Missed by prior brief)** PR #4270 `fix(integrations): short-circuit terminal errors in WorkflowExecutor retry` merged 2026-12-25T04:27Z, 17 minutes after the 2026-12-25 routine commit. It replaced the previously-flagged `fast-path` retry of terminal errors (`crates/integrations/src/workflow_executor.rs`).

## What's next — top 5

1. **Rebase #4261 onto dev**, re-run CI and merge; then continue moving Postgres-dependent suites into the pg-integration lane in batches. Only item with a hard CI-failing date (2027-02-19). — owner: pm-backend
2. **Rebase #4245** (cascade-drop offline edits), resolving the add/add conflict in `useOfflineSupport.test.ts`, then merge (issue #4254). — owner: pm-frontend
3. **Close the stale CI-fix PRs** (#4006/#4018/#4019/#4024/#4025/#4028/#4031) and #4215 after confirming #4235 covers its tie-timestamp case. — owner: pm-tech-lead
4. **Unmount or 501 the portal-integration surface** (`integrations/install.rs:1732,1909` list stubs + `webhook/portal.rs` id-blind receiver) until persistence + org scoping land. High-severity security gap from today's pm-security rotation. — owner: pm-security
5. **Start the next Track-1 decomposition** — split one of `financial.rs` (2717 lines), `repositories/lease.rs` (2523), or `llm_document.rs` (2281) along a domain seam. Modules-under-watch 3/6 → 4/6. — owner: pm-backend

## Blockers

- **#4245** — non-mechanical test-file conflict in `useOfflineSupport.test.ts`; auto-rebase exhausted. owner: pm-frontend
- **#4269** — portfolio-analytics pagination; #4144 closed unmerged, needs a fresh attempt. owner: pm-data
- **Mobile-native (KMP) track** — parked; `dl.google.com` egress not enabled; re-scoped out of the sprint, target 2027-Q1. owner: pm-devops

## Role focus today

- **pm-security** (role rotation idx 5 → 6): Static review passed on the widget trio (#4277–#4279) — no cross-tenant leak introduced. But the `/integrations/...portals` + `/integrations/webhooks/portal/{id}` surface is a false-success stub: `list_portal_connections` + `list_portal_inquiries` return `Ok(Json(Vec::new()))`, `create_portal_connection` returns 201 with a webhook URL without persisting, the webhook receiver ignores `connection_id`. Recommendation: unmount or 501 until a persistent implementation with RLS + two-org negative tests lands.
- **pm-scrum-master** (always-on): main delivery lever this week is quarantine burn-down — current pace misses the 2027-02-19 deadline. Secondary lever is closing the 7 superseded CI-fix PRs and un-drafting #4245 (offline) + #4261 (rls_smoke_tests).

## Coverage upkeep

- `coverage.json` regenerated `generated=2026-12-26T04:15:07Z` (upkeep mode — no story structural changes).
- Rotating epic index: 9 → 10 (of 13 distinct epics). Epic re-checked this run inherits unchanged story evidence (no merged PR this run matched an epic story-id keyword).
- `scan_kind` stays `upkeep`; authoritative rebuild requires `/ppt-project-management scan` on demand (not from the cloud routine).

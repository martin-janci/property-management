# pm-scrum-master — 2026-12-26

<sub>Last run: 2026-12-26 by routine</sub>

## Summary

Delivery coverage is closed (49/49 stories done, 13/13 epics), so work is the hardening sprint: modules-under-watch is 3/6 by line count and quarantine is 62/201. Quarantine is the main risk, with 139 rows left and 55 days to 2027-02-19 (about 2.5/day, against about 1.8/day since 11-21).

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done

## Shipped since last run (2026-12-25 → 2026-12-26)

- #4277 code-review-mobile-rn-widget-remove-no-rollback — unregister native widget before deleting JS config
- #4278 code-review-mobile-rn-widgets-native-halt — isolate per-widget native refresh in updateAllWidgets
- #4279 code-review-mobile-rn-widgets-i18n-labels — localize widget quick-action + announcement labels
- #4270 (merged 2026-12-25T04:27Z, missed by the previous brief) fix(integrations): short-circuit terminal errors in WorkflowExecutor retry

## Next actions (top 6)

1. [high] Rebase #4261 onto dev, re-run CI and merge it; then continue moving Postgres-dependent suites into the pg-integration lane in batches — owner: pm-backend. DoD: #4261 green and merged (its only failing check is cargo-deny from 12-23, before the #4275 fix); registry below 139; a next batch is claimed.
2. [high] Rebase #4245 (cascade-drop offline edits), resolving the add/add conflict in `useOfflineSupport.test.ts`, then merge (issue #4254) — owner: pm-frontend. DoD: merged with CI green and #4254 closed.
3. [medium] Close the superseded PRs: #4006 / #4018 / #4019 / #4024 / #4025 / #4028 / #4031, and #4215 after confirming #4235 covers its tie-timestamp case — owner: pm-tech-lead.
4. [medium] Split one of `financial.rs` (2717 lines), `repositories/lease.rs` (2523) or `llm_document.rs` (2281) along a domain seam — owner: pm-backend. DoD: behaviour-preserving PR, tests green, modules-under-watch 4/6.
5. [medium] Implement `list_portal_connections` and `list_portal_inquiries` (`integrations/install.rs:1732,1909`), which return empty lists despite a backing table, and remove the duplicate `AND status = 'active'` at `voting.rs:1376-1377` — owner: pm-backend.
6. [low] Reconcile sprint-status.yaml: mark `watch-reality-server-routes-sso` done (`sso/mod.rs` is now 216 lines, under the 250 threshold) and set modules-under-watch items_completed to 3; remaining watch module is named `lease.rs`, not `lease_abstraction.rs` as project-state.md says — owner: pm-scrum-master.

## Risks

- Quarantine burn-down misses 2027-02-19 and the age gate fails CI. The count has not moved since 12-20. (high / high — mitigation: fixed quarantine slot per dispatcher cycle; batch by shared lane)
- Approved or ready PRs go stale on non-mechanical conflicts (#4245; #4144 was closed unmerged). (medium / medium — mitigation: manual rebase owner within 48h of auto-rebase exhaustion)
- Stale CI-fix PRs get merged late and reintroduce a migration renumbering. (low / high — mitigation: close them)
- Dependabot queue ages (cargo, npm, kotlin, ktor, gradle, compose, tokio, Expo and utoipa majors). (medium / low — mitigation: weekly triage by pm-devops)

## Open questions

- Is #4215 fully superseded by #4235? Inferred from the prior run's notes and overlapping files; diffs were not compared.
- Which owner picks up #4269 (portfolio-analytics pagination) now that #4144 is closed unmerged?
- Is #3215 (self-approval blocked) still a live problem, given that PRs are merging?
- Do the mobile widget churn hotspots (`WidgetBridge.ts`, `WidgetDataProvider.ts`) need a follow-up, or are they just the #4277–#4279 fixes? Backlog item `churn-mobile-widgets-widgetbridge` is open.

## Decisions needed

- Set a fixed quarantine allocation per dispatcher cycle for January — owner: pm-scrum-master with pm-backend.
- Close the seven stale CI-fix PRs and #4215 — owner: pm-tech-lead.
- Close or keep #3215 — owner: pm-devops.
- Triage the 6 `needs-human-judgement` backlog items — owner: pm-tech-lead.

## Blockers

- #4245 offline 4xx cascade-drop (#4254) — non-mechanical test-file conflict; auto-rebase exhausted. owner: pm-frontend
- #4269 portfolio-analytics pagination — PR #4144 closed unmerged; needs a fresh attempt. owner: pm-data
- Mobile-native (KMP) track, 4 parked items (#4263) — `dl.google.com` egress not enabled; re-scoped out of the sprint, target 2027-Q1. owner: pm-devops

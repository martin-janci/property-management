# pm-scrum-master — 2026-12-22

## Summary

All 13 delivery epics (49 coverage stories) are done, so work is now the hardening sprint: decomposition 2/6, quarantine 62/201 with 139 open and due 2027-02-19. The 48h merges were mostly code-review fixes and moved neither counter after #4236 reconciled it.

## Exec summary

20 PRs merged since 12-20, so merging is working despite open issue #3215 saying it is wedged. Quarantine is the main schedule risk: 139 tests in 59 days needs about 2.4/day, against about 2/day averaged since 11-21. Two of 3 open PRs have merge conflicts (#4144, #4245) and the third has changes requested (#4249). `sprint-status.yaml` is out of date on the SSO split and on a worker-supervision follow-up that the code shows as done.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 13/13 done (coverage scope).
- **Tracks:** modules-under-watch 2/6; quarantine burn-down 62/201 (139 open, all pm-backend; census re-run today); mobile-native (KMP) rescoped-out 0/4.

## Shipped since last run

- #4235 keyset saved-search matcher with persisted watermark id (resolves #4228)
- #4236 Track 2 counter reconcile + removal of 5 stale quarantine rows
- #4238 lease extraction fails closed (501); #4239 corrupt layout draft returns 500 not 422
- #4246 offline-queue enqueue serialized (silent data loss); #4250 RN announcements i18n; #4251 voice module tests
- #4237, #4240, #4242, #4244, #4247 ppt-web UI error-state, logging, i18n, retry fixes
- #4234 DocumentSearch timer leak
- #4230–#4233, #4241, #4248 reality-web guard, SSR, i18n fixes
- #4243 reality screen-map drift sync

## What's next — top 5

1. **Burn down quarantine in batches** by moving Postgres-dependent suites into the pg-integration lane — only item with a hard CI-failing date. — owner: pm-backend
2. **Rebase #4245 (cascade-drop offline edits)**, re-run CI and merge. Approve verdict given; now conflicting. — owner: pm-mobile
3. **Address changes-requested verdict on #4249** (surface offline queue write failures). — owner: pm-mobile
4. **Rebase and undraft #4144** (portfolio-analytics pagination; approve verdict since 12-16, now conflicting). — owner: pm-data
5. **Finish SSO decomposition.** `pm_client.rs` and `mobile.rs` exist; `mod.rs` still 1025 lines (657 non-blank-non-comment) against 250 LoC threshold. — owner: pm-backend

## Blockers

- Mobile-native (KMP) track, 4 parked items — cloud-runner dl.google.com egress (or ppt-bridge MCP) never enabled — owner: pm-devops
- #4144, #4245 — merge conflicts with dev — owner: pm-data / pm-mobile
- #4046 (approved PR #4016 worker-supervision contract test) — stalled on a non-mechanical conflict — owner: pm-qa

## Role focus today

- pm-backend: Quarantine burn-down first, then SSO decomposition
- pm-mobile: #4245, then #4249
- pm-data: Unstick #4144
- pm-devops: Decide #3215 and the KMP egress item
- pm-qa: Resolve the #4046 conflict
- pm-scrum-master: Tracker and sprint-status reconcile

## Open questions

- How are PRs getting merged while #3215 (self-approval blocked) is still open? Not checked.
- Do #4235 and #4145 fully resolve #4217 and #3104? Not verified in code.
- Is #3996 (duplicate migration 00252, unsupervised workers) now stale?

## Decisions needed

- Close #3215 as resolved, or keep as live blocker — owner: pm-devops
- Commit an owner and date for the KMP egress unblock, or leave the 4 items parked — owner: pm-devops
- Set a fixed quarantine allocation per dispatcher cycle for January — owner: pm-scrum-master with pm-backend
- Triage needs-human-judgement stalled-PR backlog entries (6: #2555, #2559, #4018, #4019, #4024, #4025) — owner: pm-tech-lead

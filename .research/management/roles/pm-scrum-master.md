# pm-scrum-master — 2026-12-12

> Always-on. Synthesized by the Phase 1.6 orchestrator from Phase 1 inputs + sprint-status.yaml + coverage.json (Task tool not available in this cloud session; scope-limited static analysis per skill contract).

## Summary

Sprint "Hardening & Refactor" ships a 17-PR cycle: first SSO decomposition seam (#4053 roles.rs extract, counter stays 2/6 until sso.rs is fully split), two mobile-RN test gaps closed (#4063 sync components, #4047 AnnouncementDetailScreen), vitest 4→5 workspace bump (#4054), reality→PM client retry hardening (#4055), portfolio KPI catalog (#4056), quarantine 10-week slice plan (#4057), fix-to-test map for #3985 (#4058, exposes 35 untested P1 fixes), webhook SSRF hardening (#4060), QR silent-no-op fix (#4062), and 00252 migration repair runbook (#4052 open). The cycle is **not quiet** — it surfaced a high-impact QA finding (35 untested P1 security/auth/money fixes) and crossed the first SSO decomposition line.

## Next actions

| # | Action | Priority | Dependency | Definition of done |
|---|---|---|---|---|
| 1 | Shepherd the P1 regression-test back-fill track (#3985 fix-to-test-map) — one authz cluster PR this week | high | pm-qa capacity | Covered-fraction moves from 15/52 by ≥3 clusters in-sprint |
| 2 | Keep the rebase-merge cadence tight once dev base is green (PR #4052) — feed #4013 + #4016 through the dispatcher fast-path | high | pm-qa dev-base-green gate (action 3 of pm-qa) | Approved queue drains; worker-supervision contract test running on CI |
| 3 | Record the SSO roles.rs extraction in `sprint-status.yaml` (`current_sprint.development_status.watch-reality-server-routes-sso` note) — DO NOT flip the 2/6 counter | low | none | yaml note added; counter preserved; sprint-status reconciles with coverage |
| 4 | Decide track-3 (mobile-native, 4 blocked items) rescope-vs-unblock-date — assign a concrete pm-devops owner-and-date for #2652/#2966 OR formally re-scope out of this sprint | medium | pm-devops availability | Decision recorded in `decisions.md` and reflected in `current_sprint.workstreams.mobile-native-backlog.status` |
| 5 | Resolve stalled-pr follow-up issue #4034 (PR #3987 sprint-status counter, non-mechanical conflict) | medium | none | Issue closed with either a merged counter PR or an explicit abandonment note |
| 6 | Fold the #4063/#4047/#4054 mobile RN test-add dividend into a single sprint-note as a parallel hardening axis to Track 1 | low | none | sprint-status.yaml carries one note linking the three merges; action-list item `pm-scrum-master-shepherd-mobile-coverage-dividend-2026-12-12` closed |

## Risks

| Risk | P | I | Mitigation |
|---|---|---|---|
| Dev base CI red (00252 + yanked crate) blocks the approved-queue rebase chain | high | high | Block rebases until one green dev run post-#4052; see pm-qa action 3 |
| Mobile-native track 3 (4 items) remains blocked ~21 days with no owner-and-date | med | med | Force a rescope-vs-unblock decision this cycle (action 4) |
| SSO decomposition stalls at "first-seam carved" — pattern risk now that a partial carve exists | med | med | Pre-plan second/third seam targets in sprint-status Track 1 notes before next cycle |

## Open questions

- Should the SSO decomposition counter definition include "first-seam carved" as a partial-done signal, or stay strictly binary?
- Is #4052 the right landing place for the dev-base-green signal, or should it also carry the yanked-crate lockfile bump?

## Decisions needed

- Adopt the pm-qa hot-path test-coverage ratchet on backend.yml — owner: pm-tech-lead
- Track-3 rescope-vs-unblock-date — owner: pm-scrum-master (this role; stake it in next planning)
- Quarantine surge cadence approval (18–24/wk W4–W10) — owner: pm-scrum-master

## Shipped since last run (for digest)

- #4063 code-review-mobile-rn-sync-components (30 jest cases, offline-sync UI covered)
- #4062 gh-issue-4033 QR contact/building_access silent no-op fix
- #4060 gh-issue-4050 webhook SSRF hardening (fail closed)
- #4058 pm-qa 3985-fix-to-test-map (35 P1 back-fills queued)
- #4057 pm-qa quarantine weekly slice plan
- #4056 pm-data portfolio-metric-catalog + trends currency NOT NULL
- #4055 pm-integration reality→PM client bounded retries
- #4054 pm-frontend vitest 4→5 workspace bump
- #4053 pm-scrum-master SSO roles.rs extract (first seam)
- #4052 pm-backend 00252 duplicate-migration repair runbook (open)
- plus 7 lower-impact merges

## Sprint progress

- sprint: "Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog"
- epics_done: 0 (tracks: 0/3)
- epics_total: 3 (workstreams)

## Blockers

- mobile-native-kmp track 3 — blocked on #2652/#2966 cloud-runner egress — owner: pm-devops
- Stalled-pr follow-up #4034 — PR #3987 sprint-status counter — owner: pm-backend
- Dev base CI red — 00252 duplicate migration + yanked crate — owner: pm-backend (#4052 open)

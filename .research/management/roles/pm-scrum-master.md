# pm-scrum-master — 2026-12-05

## Summary

Quiet 24-h window — zero application-code PRs merged on `dev`; only
`.research/` dispatcher chore commits landed. One build-break fix is live and
urgent: **PR #4006** (`fix(db): resolve duplicate migration version 00252 +
bump yanked pin-project-lite`) must land to turn `backend.yml` green on `dev`.
Open issue `#3996` tracks the other half from merged PR #3794 (fire-and-forget
`tokio::spawn` workers in reports/automation engine) — explicitly deferred,
needs a follow-up PR.

## Shipped since last run

- _(none)_ — 14 commits on `dev` in the last 24 h are all
  `chore(research): dispatcher …` on `.research/` paths; no application-code
  PRs merged.

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (started 2026-11-21)
- Workstreams:
  - **modules-under-watch** in-progress **2/6** (vote, reports decomposed; 4
    remain: sso, financial, lease, llm_document)
  - **quarantine-burn-down** in-progress **3/201** → registry now **195**
    rows (3 more burned since last sprint-status edit); 74 days to 2027-02-19
  - **mobile-native-backlog** nominally **blocked 0/4**, but both tracking
    issues (#2652, #2966) are closed on GitHub — disposition drift
- Epics: 1/3 workstreams `done`

## Watch

- **Open PR #4006** (martin-janci, not-draft, updated 2026-12-04T04:49Z) —
  build-break fix for 00252 migration + `pin-project-lite` yanked bump. **Must
  land** to unblock `backend.yml`.
- **Closed-not-merged PR #4011** (same subject as #4006) — superseded on
  2026-12-04T04:48Z; replacement is #4006.
- **Open issue #3996** (labels `follow-up`, `from-merged-review`) — tracks both
  the 00252 duplicate (resolved via #4006) and the fire-and-forget worker
  supervision (deferred half).

## Risks

- **`backend.yml` red on `dev` until #4006 merges** — every backend PR
  inherits the failure; no safe merge window. Mitigation: land #4006 ASAP;
  mechanical rename + single-line Cargo.lock bump.
- **Fire-and-forget worker supervision** — PR #3794 landed report + automation
  engine workers using `tokio::spawn` on `_`-prefixed JoinHandles (panic
  silently kills the loop). Pattern is repo-wide and pre-existing, but the two
  newly-spawned workers touch user-visible paths (report generation,
  automation rule execution). Mitigation: #3996 tracks it; file a sprint-level
  follow-up.
- **Mobile-native track disposition drift** — tracking issues #2652 + #2966
  CLOSED but sprint-status rollup still `blocked`. Either the track is
  actually unblocked (and we should ship KMP) or the closures were premature
  (and we should reopen). Mitigation: pm-devops decides this run.

## Next actions

1. **[high]** Land PR #4006 — build-break fix on `dev`. Owner: pm-backend.
2. **[medium]** File worker-supervision follow-up for #3996 (deferred half of
   PR #4006) — proper panic-detection / restart for report + automation
   engine workers in `api-server/src/main.rs`. Owner: pm-backend.
3. **[medium]** Resolve mobile-native disposition drift — either claim one KMP
   backlog item as a cloud-build smoke or reopen #2652/#2966. Owner: pm-devops.
4. **[medium]** Burn down quarantine rows this sprint — pm-backend 190 rows is
   the long pole (74 days to deadline). Owner: pm-backend.
5. **[medium]** Decompose the next watch module (sso/financial/lease/llm_document)
   one per PR. Owner: pm-backend (with pm-tech-lead for ordering).

## Open questions

- _(none this run)_

## Decisions needed

- **Worker-supervision follow-up priority** — treat as hotfix (block next
  release) or sprint-level backlog item? owner: pm-tech-lead.
- **Mobile-native KMP track disposition** — claim-smoke or reopen? owner:
  pm-devops.

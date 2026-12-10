# pm-scrum-master — 2026-12-10

## Summary

Second consecutive 24h window with zero merges on `dev`; backend CI
still wedged. Since yesterday's run two things changed: (1) PR #4031
opened (2026-12-09 14:28Z) as a narrow 10-line lockfile-only
`cargo update` for the cargo-deny advisories — the cleanest cargo-deny
unblock in the queue; (2) two post-merge follow-up issues
**#4032** (NFC `validFrom` ignored, PR #3976) and **#4033** (QR
scan silent no-op consumers, PR #3957) opened and were auto-ingested
into `action-list.json` as `gh-issue-4032` / `gh-issue-4033`. Coverage
stays 49/49 done, so the roadmap stays sprint-driven.

## Shipped since last run

- **Nothing merged**. Commits on `dev` since 2026-12-09T04:18Z are
  routine dispatcher chore + a small pagination-tests touch.

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog (started 2026-11-21).
- modules-under-watch: **2/6** in-progress (vote + reports done;
  sso, financial, lease, llm_document remain).
- release-248-quarantine-burndown: **3/201** done → 198 open; owner
  split pm-backend 190 / pm-devops 6 / pm-security 2; no visible
  progress since PR #3807 on 2026-11-25 (15 days ago); 72 days left
  against the 2027-02-19 deadline.
- mobile-native-backlog: **blocked 0/4** on #2652 / #2966; no
  disposition change this cycle.

## Next actions

- [high] Dispatch #4031 (lockfile-only cargo-deny fix) as the single
  canonical cargo-deny unblock; close #4006/#4018/#4024/#4025/#4027/
  #4028/#4030 as superseded in the overlap. — dep: pm-devops.
  - DoD: #4031 merged, no cargo-deny red across the open queue.
- [high] Land #4019 (renumber `00252_automation_engine` → `00254`)
  as the single canonical migration-collision fix. — dep: pm-backend.
  - DoD: #4019 merged; `backend/crates/db/migrations/` has no duplicate
    `NNNNN_` prefix.
- [high] Rebase or split PR #4029 (rounds 18-37) onto the fixed `dev`
  AFTER #4031 + #4019 land; verify no migration prefix collision
  and no `Cargo.lock` conflict against the pin updates.
  — dep: pm-backend.
  - DoD: #4029 rebased, re-reviewed, or formally split.
- [high] Shepherd PR #4010 (voice-webhook RLS no-release-on-error)
  as the first security PR to merge once the base is green.
  — dep: pm-security.
  - DoD: #4010 merged on a green base.
- [medium] Re-tag `gh-issue-4032` + `gh-issue-4033` as
  `owner_role: pm-frontend` (both are React Native mobile, not
  backend) so they do not queue under the KMP cloud-runner block.
  — dep: pm-scrum-master.
  - DoD: Both rows updated in `action-list.json`, priority set.
- [medium] Add a `backend.yml` early-stage guard on duplicate
  migration numeric prefixes AND a scheduled nightly `cargo-deny`
  on `dev`. — dep: pm-devops.
  - DoD: Both workflow entries exist; a seeded dry-run of the
    duplicate-prefix guard fails as expected.

## Risks

- **[high/high]** Seven overlapping cargo-deny + migration-00252 fix
  PRs + #4031 racing to merge. Whichever merges first forces every
  other to rebase; a second merge from the set without triage
  re-introduces a collision or re-pins over #4031.
  - Mitigation: Explicit "superseded by #4031 + #4019" comment on
    each, close before any merges.
- **[medium/high]** release-248 quarantine burn-down at **zero merged
  progress since 2026-11-25**; 72 days left against a shared
  2027-02-19 deadline enforced by `quarantine-age-gate.yml`.
  - Mitigation: Next pm-backend dispatcher slot on a 10-20-row
    gated-Postgres-lane PR.
- **[medium/medium]** Track 3 (mobile-native, 4 items) has sat
  `blocked` for 19 days with no concrete owner for the
  #2652 / #2966 unblock. The sprint carries a workstream that cannot
  move.
  - Mitigation: Formal pm-devops owner-and-date for the unblock, or
    re-scope Track 3 out of the current sprint.

## Blockers

- [item: backend-ci-wedge-on-dev] CI red on `dev` on two base-level
  breakages (cargo-deny advisories + migration 00252 collision).
  Seven overlapping fix PRs. No merges in 48h. — owner: pm-devops.
- [item: mobile-native-backlog] 4 KMP items structurally unclaimable
  until #2652 / #2966 egress fix. — owner: pm-devops.
- [item: quarantine-burndown-stall] 190 pm-backend rows, zero merged
  progress in 15 days. — owner: pm-backend.

## Open questions

- Do #4006 and #4019 both renumber to 00254, and if yes which is the
  intended canonical PR?
- Is the dispatcher currently opening PRs against the red base, or
  is it holding until CI clears? (The 7-way racing-fixes pattern
  suggests it is still opening them.)
- Should #4029 be formally held (converted to draft) until the base
  is green?
- Who owns the Track 3 (mobile-native) unblock date — pm-devops has
  the role, but no concrete person-week has been scheduled against
  #2652 / #2966 since 2026-10-01.

## Decisions needed

- Single canonical cargo-deny PR: **#4031** (recommended) vs any of
  #4006 / #4018 / #4024 / #4025 / #4027 / #4028 / #4030 — owner:
  pm-devops.
- Single canonical migration-collision PR: **#4019** (recommended)
  vs #4006 — owner: pm-backend.
- Hold vs rebase #4029 — owner: pm-tech-lead.
- Re-scope Track 3 (mobile-native) out of the sprint until the KMP
  cloud-runner is unblocked — owner: pm-scrum-master.

## sprint_progress

- sprint: "Hardening & Refactor - Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog"
- epics_done: 13
- epics_total: 13

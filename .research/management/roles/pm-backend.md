# pm-backend — 2026-12-10

## Summary

Second consecutive 24h window with zero merges on `dev`. The backend CI
pipeline is still wedged at the base on two independent breakages
(cargo-deny advisories + duplicate migration 00252 — #4026 / #3996);
the open-PR queue now holds **seven** overlapping fix attempts
(#4006/#4018/#4019/#4024/#4025/#4027/#4028/#4030) plus **PR #4031**
(new, 2026-12-09 14:28Z) which is the narrowest clean fix yet
— a **10-line lockfile-only `cargo update`** that clears the three
`serde_json` RUSTSEC advisories and the yanked `serde`/`pin-project-lite`
rows, with zero source / migration changes and therefore the lowest
rebase-conflict blast radius of any open candidate.

## Next actions

- **[high]** Shepherd PR #4031 as the canonical cargo-deny fix. It is
  `backend/Cargo.lock`-only (10 lines, 5 crates), does not touch
  migration 00252, and cannot double-apply a rename or re-pin that the
  other overlapping PRs attempt. Pair it with ONE migration-only PR
  (prefer #4019 renumber `00252_automation_engine` → `00254`) and close
  #4006 / #4018 / #4024 / #4025 / #4027 / #4028 / #4030 as superseded.
  - DoD: #4031 merged, migration PR merged, cargo-deny and
    `backend.yml` check/test jobs green on `dev`, duplicate migration
    0025x count on `dev` = 0.
- **[high]** Add a pre-merge CI guard (`backend.yml` early job) that
  rejects a push to `dev` when two files under
  `backend/crates/db/migrations/` share the same `NNNNN_` numeric
  prefix. This is the direct guard against #3996 recurring and is
  cheaper than a scheduled `cargo-deny` nightly (also useful, lower
  priority).
  - DoD: Workflow job present, fails on a seeded duplicate in a dry
    run, documented in `docs/git-workflow.md` or
    `backend/crates/db/migrations/README.md`.
- **[high]** Rebase or split PR #4029 (rounds 18-37, multi-feature)
  onto the fixed `dev` once the base is green, and verify its diff
  does NOT include another colliding migration number or touch
  `backend/Cargo.lock` against the #4031 pin. A large PR merged
  alongside the two unblockers is high-blast-radius.
  - DoD: #4029 rebased, confirmed no migration collision, no
    Cargo.lock conflict, re-reviewed, or formally split into
    themed sub-PRs.
- **[medium]** Fold the watch-list vs churn mismatch into the Track 1
  sequencing. The current open hotspots —
  `backend/servers/api-server/src/routes/common/tasks.rs` (366 LoC
  churned 14d), `financial.rs` (243), `automation.rs` (204),
  `person_month_submissions.rs` (178), `membership.rs` (173) — only
  partially overlap the 6-module watch list. Open a decomposition
  triage note for `common/tasks.rs` + `automation.rs` + `membership.rs`
  (not in current Track 1), and sequence the four remaining Track 1
  decompositions (sso, financial, lease, llm_document) one PR at a
  time.
  - DoD: `docs/process/triage/2026-12-10-watch-module-rescope.md`
    (or extension of the 2026-11-25 note) + updated
    `current_sprint.workstreams.modules-under-watch` items/owners.
- **[medium]** Triage mobile-RN follow-ups #4032 (NFC `validFrom` gap)
  and #4033 (QR scanner `onSaveContact` / `onBuildingAccess` silent
  no-op). Both are already in `action-list.json` as `gh-issue-4032` /
  `gh-issue-4033` but have no owner_role or priority set. #4032 is
  security defense-in-depth (medium); #4033 is UX-with-security-tint
  (medium). Both are RN mobile (not backend), so reassign
  `owner_role: pm-frontend` in the action list to prevent them
  queuing against the KMP cloud-runner block.
  - DoD: Both items re-tagged `pm-frontend`, priority set,
    linked plans drafted in `.research/plans/` if not already.
- **[medium]** Resume the release-248 quarantine burn-down for
  `pm-backend` (190 rows). Zero merged progress since PR #3807 on
  2026-11-25 — ~72 days until the 2027-02-19 shared deadline. Open a
  dedicated gated-Postgres-test lane PR for the first 10-20
  "requires Postgres test DB" rows.
  - DoD: PR open that moves ≥10 rows out of `registry.toml` by
    enabling them in a gated lane rather than bumping `due`.

## Risks

- **[high/high]** Seven overlapping cargo-deny / migration-00252 fix
  PRs (#4006 / #4018 / #4024 / #4025 / #4027 / #4028 / #4030) PLUS
  #4031 are open simultaneously. Whichever one merges first forces
  every other to rebase through the same two conflict zones
  (`Cargo.lock` + a migration rename); a second merge from this set
  without triage will re-introduce a migration collision or re-pin
  `pin-project-lite` to an already-updated row. The dispatcher's auto-
  rebase cannot resolve this because the "correct" winner is a human
  judgment call.
  - Mitigation: Explicitly close #4006 / #4018 / #4024 / #4025 /
    #4027 / #4028 / #4030 as superseded with one comment each
    pointing at #4031 (cargo-deny) + #4019 (migration renumber);
    do the triage before any of them merges.
- **[medium/high]** `#4029 rounds 18-37` is a cross-stack feature
  grab-bag merged into a red base. If it lands alongside the
  CI-unblock pair without a rebase check it is likely to carry an
  independent migration number collision or lockfile drift from its
  own `cargo update` footprint.
  - Mitigation: Hold #4029 behind the two unblockers; require a
    post-rebase check for new migration prefixes.
- **[medium/medium]** `backend.yml` `cargo-deny` has been red at least
  since 2026-12-07 with no blocking advisory alert — the `serde_json`
  advisories (and the yanked `pin-project-lite`) reached `dev`
  unnoticed. Without a scheduled nightly on `dev`, the same class of
  drift will recur.
  - Mitigation: Add a scheduled `cargo-deny check` on `dev` (cron
    nightly) that opens an issue on a hit — small workflow, low
    cost.
- **[medium/medium]** release-248 quarantine registry: 190 pm-backend
  rows, no merged progress since 2026-11-25 (15 days), 72 days left
  against the 2027-02-19 deadline. At the current zero-per-week burn
  rate the gate (`quarantine-age-gate.yml`) will fail CI permanently
  on 2027-02-19.
  - Mitigation: Allocate the next pm-backend dispatcher slot
    (post-CI-unblock) to a 10-20-row burn-down PR with a gated
    Postgres integration lane; prefer FIX+DELETE over bumping
    `due`.
- **[medium/high]** Track 1 "modules under watch" at 2/6 but the
  current churn hotspots are 50-66% outside that list
  (`common/tasks.rs`, `automation.rs`, `membership.rs`,
  `person_month_submissions.rs`). The track is not decomposing the
  files that are actually most unstable this cycle; the implicit
  "this sprint hardens the real hotspots" claim is weakening.
  - Mitigation: Re-scope Track 1 at the next pm-tech-lead rotation
    (2026-12-17) based on the current 14-day churn window, or add
    a separate Track 1b for the non-watch hotspots.

## Open questions

- Do PRs #4006 and #4019 both include the same migration renumber
  (00252 → 00254), or do they differ on which new file carries the
  Epic-83 automation engine schema? If they differ, which is the
  intended canonical target and does `_bmad-output/epics/epic-83.md`
  pin a specific migration number?
- The `.github/quarantine/registry.toml` row count was last recorded
  at 198 (201 − 3 from #3807). Has any dispatcher or manual PR trimmed
  it further since 2026-11-25, or is 198 still live?
- Is there a reason Track 3 (mobile-native, 4 blocked items) cannot
  be formally re-scoped out of the current sprint while #2652 /
  #2966 remain unowned? The current sprint has carried a known-blocked
  workstream for 19 days.
- Is #4029 planned to land BEFORE or AFTER the CI unblock? The PR
  body frames it as "finish unfinished features across the stack",
  which reads like it expects a clean base — but it is open on a
  red base and already racing the migration fix PRs.

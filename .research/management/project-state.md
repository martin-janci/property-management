# Project state — 2026-12-10

## Exec summary

**Second consecutive 24h window with zero merges on `dev`.** The backend
CI pipeline stays wedged at the base on two independent breakages:
cargo-deny advisories (`serde_json` RUSTSEC + yanked `pin-project-lite`,
issue **#4026**) AND duplicate migration 00252 (**#3996**). The open-PR
queue now carries **seven overlapping fix PRs**
(#4006 / #4018 / #4024 / #4025 / #4027 / #4028 / #4030) PLUS the new
**PR #4031** (opened 2026-12-09 14:28Z) — a 10-line lockfile-only
`cargo update` which is the narrowest clean cargo-deny unblock in the
queue. Two new post-merge follow-up issues opened: **#4033** (QR scan
contact/building_access payloads have no wired consumer — silent
no-op, mobile RN, PR #3957 follow-up) and **#4032** (NFC credential
`validFrom` lower bound ignored, mobile RN, PR #3976 follow-up); both
auto-ingested by the dispatcher as `gh-issue-4033` / `gh-issue-4032`
but currently tagged `pm-backend` when they are mobile RN (frontend).

`coverage.json` is **49/49 stories done** across 13 epics so planning
stays driven by the hardening sprint in `sprint-status.yaml`. Track 1
still at 2/6 decomposed; Track 2 at zero merged progress since 2026-11-25
(198 rows remain, 72 days to deadline); Track 3 still blocked.

**Rotating role focus today**: pm-backend. Clearest recommendation:
land **#4031** (cargo-deny) + **#4019** (migration renumber) as the
canonical pair and close the other seven racing PRs as superseded
*before* any of them merges — otherwise the first merge winner forces
the other six through a rebase on `Cargo.lock` + a migration rename.

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (started 2026-11-21;
  the earlier delivery sprint closed 2026-11-21).
- Workstreams:
  - **modules-under-watch** in-progress — **2/6** (reports, vote
    shipped; sso / financial / lease / llm_document remain).
  - **release-248-quarantine-burndown** in-progress — **3/201**
    recorded; 198 remaining (pm-backend 190, pm-devops 6,
    pm-security 2); deadline 2027-02-19 (~72 days left); **zero
    merged progress since PR #3807 on 2026-11-25** (15 days).
  - **mobile-native-backlog** **blocked 0/4** (#2652, #2966 on
    cloud-runner egress; owner pm-devops; 19 days without owner-and-
    date).
- Workstreams rollup: 0/3 done.

## Shipped since last run

- **Nothing merged** since 2026-12-09T04:18Z. Commits on `dev` this
  window are routine dispatcher chore + a minor
  `agency_imports_pagination_tests.rs` +31 edit.

## What's next (top 5)

1. **[high]** Dispatch **PR #4031** (lockfile-only cargo-deny fix) as
   the canonical cargo-deny unblock and close #4006 / #4018 / #4024 /
   #4025 / #4027 / #4028 / #4030 as superseded (owner pm-devops).
2. **[high]** Land **PR #4019** (migration renumber `00252 → 00254`)
   as the canonical migration-collision fix; close #4006 (bundles
   both) on the duplicate side (owner pm-backend).
3. **[high]** Rebase or split **PR #4029** (rounds 18-37, multi-
   feature) onto the fixed `dev` AFTER #4031 + #4019 land; verify no
   further migration collision or `Cargo.lock` drift (owner pm-backend
   / pm-tech-lead).
4. **[high]** Shepherd **PR #4010** (voice-webhook RLS no-release-on-
   error) as the first security PR to merge once the base is green
   (owner pm-security).
5. **[medium]** Re-tag `gh-issue-4032` + `gh-issue-4033` as
   `owner_role: pm-frontend` (both are React Native mobile, not
   backend) and set priority (owner pm-scrum-master); add the
   `backend.yml` duplicate-migration-prefix guard + scheduled
   nightly `cargo-deny` on `dev` (owner pm-devops).

## Blockers

- **Backend CI / merge pipeline on `dev`** — cargo-deny advisories
  (`serde_json`, yanked `pin-project-lite`) + duplicate migration
  00252 block every backend PR. **Seven overlapping fix PRs** +
  #4031; none merged; dispatcher still opening more. Owner:
  pm-devops.
- **release-248 quarantine burn-down stall** — 190 pm-backend rows,
  zero merged progress in 15 days, 72 days left against the shared
  2027-02-19 deadline enforced by `quarantine-age-gate.yml`. Owner:
  pm-backend.
- **mobile-native-backlog workstream (4 items)** — KMP cloud-runner
  builds unavailable (#2652, #2966), 19 days without an owner-and-
  date for the unblock. Owner: pm-devops.

## Role focus today

- pm-backend (rotating) + pm-scrum-master (always-on).

### pm-backend one-line summary
Backend CI still wedged; #4031 is the narrowest clean cargo-deny fix
(lockfile only, 10 lines, 5 crates) and should land paired with #4019
(migration renumber) while the other 7 racing fix PRs are closed as
superseded; churn hotspots (`common/tasks.rs`, `automation.rs`,
`membership.rs`) still sit outside the Track 1 watch list so a mid-
sprint re-scope is due.

### pm-scrum-master one-line summary
Zero merges in 48h; the fix-PR queue ballooned to 7 overlapping
cargo-deny + migration attempts plus #4031; coverage at 49/49 done so
roadmap stays sprint-driven; six next actions focused on triaging the
racing fix PRs down to a canonical pair, re-tagging two mobile-RN
follow-up issues, and re-opening the Track 2 burn-down.

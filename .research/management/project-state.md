# Project state — 2026-12-09

## Exec summary

Still zero code merged in the last ~24h. The merge pipeline is **wedged**
on two independent base-level breakages: cargo-deny red
(`serde_json` advisories + yanked `pin-project-lite` — issue **#4026**)
AND duplicate migration version 00252 (**#3996**). Four open PRs are
racing to unblock CI — **#4027, #4028, #4030** overlap on the
cargo-deny + migration fix, and **#4029** is a large multi-feature
"rounds 18-37" that risks compounding the Cargo.lock conflict if merged
alongside the dedicated unblocker.

`coverage.json` is **49/49 stories done**, so planning falls back to
the hardening sprint in `sprint-status.yaml`. Track 1 (modules under
watch) is at 2/6 decomposed; Track 2 (quarantine burn-down) has had no
visible progress since PR #3807 on 2026-11-25 (198 rows remain,
2027-02-19 deadline — **~72 days left**); Track 3 (mobile-native) is
still blocked on KMP cloud-runner egress (#2652, #2966).

**Rotating role focus today**: pm-tech-lead. Observation: the current
churn hotspots (`common/tasks.rs` 366 changes, `financial.rs` 243,
`automation.rs` 204 over 14d) are largely outside the 6-module watch
list, so the refactor track may not be addressing the real instability.

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (delivery sprint
  closed 2026-11-21)
- Workstreams:
  - **modules-under-watch** in-progress — 2/6 (reports, vote shipped;
    sso / financial / lease / llm_document remain)
  - **release-248-quarantine-burndown** in-progress — 3/201 recorded;
    198 remaining (pm-backend 190, pm-devops 6, pm-security 2);
    deadline 2027-02-19
  - **mobile-native-backlog** **blocked 0/4** (#2652, #2966 on cloud
    runner egress)
- Workstreams rollup: 0/3 done

## Shipped since last run

- **Nothing merged** since 2026-12-08T04:21Z. 5 commits on `dev` this
  window are all routine/dispatcher chore (`.research/`-only).

## What's next (top 5)

1. **[high] Pick the canonical CI-unblock PR** — merge one of #4027 /
   #4028 / #4030 (cargo-deny + migration 252 fix), close the others as
   superseded (owner pm-devops).
2. **[high] Confirm #3996 migration 00252 collision resolved on dev**
   — the #4026 body says it still breaks check/test/test-shards, so a
   green cargo-deny alone will not unblock merges (owner pm-backend).
3. **[high] Rebase or split #4029** (rounds 18-37) onto the fixed
   `dev` and verify it doesn't add another colliding migration number
   (owner pm-backend / pm-tech-lead).
4. **[medium] Add CI guards**: migration-number uniqueness check + a
   scheduled cargo-deny run on `dev` so advisory drift surfaces before
   the merge window (owner pm-devops).
5. **[medium] Sequence the remaining 4 Track 1 decompositions** (sso,
   financial, lease, llm_document) and pair them with the actual
   churn hotspots — several are not in the current 6-module watch list
   (owner pm-backend / pm-tech-lead).

## Blockers

- **Backend CI / merge pipeline on `dev`** — cargo-deny advisories
  (`serde_json`, yanked `pin-project-lite`) + duplicate migration 00252
  block every backend PR. Three overlapping fix PRs open; none merged.
  Owner: pm-devops.
- **mobile-native-backlog workstream (4 items)** — KMP cloud-runner
  builds unavailable (#2652, #2966). Owner: pm-devops.

## Role focus today

- pm-tech-lead (rotating) + pm-scrum-master (always-on).

### pm-tech-lead one-line summary
Merge pipeline wedged at the base on two independent failures; Track 1
refactors at 2/6, Tracks 2–3 stalled. Six concrete next actions (two
high, three medium, one low) and four decisions needed, chief among
them the canonical CI-unblock PR and the fate of #4029.

### pm-scrum-master one-line summary
Zero merges, four overlapping CI-fix PRs, coverage at 49/49 done so
roadmap falls back to the hardening sprint; six next actions focused
on consolidating the CI fix, resuming quarantine burn-down, and
restarting Track 1 decomposition.

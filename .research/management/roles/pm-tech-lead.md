# pm-tech-lead — 2026-12-09

## Summary

The merge pipeline is wedged at the base. cargo-deny (#4026) and the duplicate migration 00252 (#3996) are both red, and four open PRs (#4027-#4030) are racing to fix the same thing. The Track 1 refactors are progressing at 2 of 6 modules done, but Track 2 (quarantine burn-down) and Track 3 (mobile-native) are stalled with no recent movement.

## Next actions

1. **[high]** Pick one of #4027/#4028/#4030 as the canonical cargo-deny fix (`cargo update -p serde_json -p pin-project-lite`), and close the other two as duplicates. Keep it separate from the large multi-feature #4029 — owner pm-devops. DoD: one lockfile-only PR is merged and `cargo deny check` is green on `dev`; duplicates are closed.
2. **[high]** Confirm the #3996 duplicate migration 00252 collision is fixed. The #4026 body says it still breaks check, test and the test shards, and a green cargo-deny alone will not unblock merges — owner pm-backend. DoD: migration numbers are unique on `dev` and `backend.yml` check, test and test-shard jobs pass.
3. **[medium]** Split or hold #4029. Do not merge a large multi-feature PR while the base is red, and require that it not touch `Cargo.lock` if it duplicates the CI fix — owner pm-devops. DoD: #4029 is either split into single-purpose PRs or rebased onto a green `dev` with its scope documented.
4. **[medium]** Add a CI guard against duplicate migration numbers (a filename-prefix uniqueness check) and a scheduled cargo-deny run on `dev`. The two base-level breakages from 2026-12-07 reached `dev` unnoticed — owner pm-devops. DoD: a required check fails on a duplicate migration prefix, and a nightly cargo-deny job opens an issue on advisory drift.
5. **[medium]** Sequence the 4 remaining Track 1 decompositions (`sso`, `financial`, `lease`, `llm_document`). Pair them with the churn hotspots: `financial.rs` repo (243 changes), `automation.rs`, `person_month_submissions.rs`, `membership.rs`, and `common/tasks.rs` (366). Several of these are not in the 6-module watch list — owner pm-backend. DoD: sprint-status lists the next 2 decomposition targets with a seam defined, and the `tasks.rs` churn cause is documented or added to the watch list.
6. **[low]** Re-evaluate Track 3 (mobile-native, blocked on #2652/#2966) and the parked NFR baselining. Either assign an owner and date to the egress unblock or explicitly defer Track 3 out of this sprint — owner pm-devops. DoD: sprint-status blocker has an owner and target date, or the track is moved to backlog.

## Risks

- **[P:high / I:high]** The base is red on two independent failures (cargo-deny advisories and the 00252 migration collision). The dispatcher is holding new claims and the approved PRs cannot merge. The self-approval limitation in #3215 is a third wedge. Mitigation: fix the lockfile and the migration collision in two minimal PRs, merge them first, then release the dispatcher hold.
- **[P:medium / I:medium]** Duplicate fix PRs (#4027/#4028/#4030) cause churn and possible Cargo.lock conflicts. If no patched serde_json exists, someone may add a `deny.toml` ignore without a security review. Mitigation: make a single owner decide. Any advisory ignore must be time-boxed with an expiry date and reviewed by pm-security.
- **[P:medium / I:high]** The quarantine burn-down (198 of 201 rows, hard deadline 2027-02-19 enforced by `quarantine-age-gate.yml`) has had no visible progress since PR #3807 on 2026-11-25. Roughly 10 weeks remain, and the CI red-base is eating backend capacity. A deadline crunch would then break CI for everyone. Mitigation: set a weekly burn-down quota and build the gated integration-test lane that converts the Postgres-required rows in bulk, instead of fixing them one at a time.
- **[P:medium / I:medium]** High-churn hotspots (`common/tasks.rs` at 366 changes, `financial.rs` repo at 243, `automation.rs` at 204) point to unstable or unowned modules. They are largely outside the 6 watch modules, so the refactor track may not address the real instability. Mitigation: review the churn causes. Either add them to Track 1 or document why the churn is expected.
- **[P:medium / I:medium]** Mobile-native (KMP) work has been blocked indefinitely. The CreateListingScreen stub, the InquiriesResponse contract mismatch, and the missing Ktor timeout and SSO error body can ship broken behaviour to the Reality Portal mobile apps, and no `jvmTest` contract tests exist. Mitigation: unblock KMP egress, or add contract tests that run on a runner that can build KMP.

## Open questions

- Is a patched serde_json published, or is an advisory ignore the only option? Which of #4027/#4028/#4030 contains the actual fix?
- What does #4029 contain, and does it overlap with the CI-unblock PRs?
- Is the 00252 migration collision (#3996) already fixed on `dev`? The #4026 body says it was "still-live" as of 2026-12-08.
- Why does `common/tasks.rs` have 366 changes in 14 days, and who owns it?
- Is `architecture.md` (1099 lines) decision log current against what is shipping?

## Decisions needed

- Which single PR is the canonical cargo-deny/lockfile fix, and may `deny.toml` carry a time-boxed advisory ignore if no patch exists? — owner: pm-devops with pm-security sign-off.
- Resolve the self-approval limitation (#3215) so the dispatcher's approved PRs can merge once the base is green — owner: pm-devops.
- Should the quarantine burn-down get a dedicated capacity allocation and a gated integration-test lane to hit 0 rows by 2027-02-19, or should the deadline be formally renegotiated? — owner: pm-backend.
- Extend or reshape the modules-under-watch list to cover the current churn hotspots, or explicitly accept that churn — owner: pm-tech-lead.

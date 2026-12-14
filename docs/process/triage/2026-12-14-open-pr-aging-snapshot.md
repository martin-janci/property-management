# Open-PR Aging Snapshot — 2026-12-14

Owner role: `pm-scrum-master` · Priority: medium

A Scrum-Master watch note recording the open-PR aging state against two
standing invariants:

1. **Dependabot-pair freshness** — the two recurring grouped Dependabot PRs
   (the Cargo `cargo-minor-patch` group and the npm `npm-minor-patch` group)
   should never age past **3 days** before they are rebased/merged or
   superseded by the next group run.
2. **Churn-driven refactor cadence** — the structural-dedup refactors that the
   research dispatcher queues off churn hotspots should keep landing at a
   steady tempo, not pile up.

This is a **planning / observation artifact only**. No PR is merged, closed,
rebased, or force-pushed by this note, and `.research/**` backlog state is left
untouched. CI conclusions are read from each PR's head-commit check runs as of
2026-12-14; "age" is measured from each PR's `created_at`.

## 1. Dependabot-pair freshness — INVARIANT HOLDS

| PR | Group | Stack | Created | Age | Head CI | Mergeable | Verdict |
|----|-------|-------|---------|----:|---------|-----------|---------|
| #4116 | `cargo-minor-patch` (7 updates) | backend (Rust) | 2026-12-13 | ~1d | ✅ green (20 success / 10 skip) | `clean` | **On-cadence — ready to merge** |
| #4110 | `npm-minor-patch` (11 updates) | frontend (JS) | 2026-12-13 | ~1d | ❌ 4 failing jobs | `unstable` | **On-cadence (age OK), but CI red** |

**Aging check: PASS.** Both members of the recurring Dependabot pair are ~1 day
old — comfortably inside the 3-day freshness window. Nothing in the pair is
stale.

**Caveat (not an aging issue):** #4110 is fresh but **red** — 4 jobs failing,
`mergeable_state=unstable`. That is a CI-health item, not an aging item: the
age invariant is about not letting the recurring group PRs rot, and it is
satisfied. #4116 is green and clean and can be merged by the maintainer now.
#4110's failures should be looked at before its next weekly group run
supersedes it, but no aging action is required today.

> Scope note: the merge of #4116 and the CI triage of #4110 are maintainer
> actions. This note takes no GitHub action.

## 2. Churn-driven refactor cadence — STEADY

The two churn-hotspot refactors called out for this watch both **landed on
2026-12-13**, so the cadence is healthy and no backlog pile-up is forming:

| PR | Refactor | Merged | State |
|----|----------|--------|-------|
| #4099 | `refactor-documents-core-rs-churn`: dedup `documents` core.rs handlers (behavior-preserving) | 2026-12-13 08:40 | ✅ merged |
| #4105 | `refactor-schedules-rs-churn`: dedup report-schedule RBAC + update validation | 2026-12-13 14:41 | ✅ merged |

Both merged into `dev` within ~6 hours of each other, same day they were
raised — the dispatcher's churn→refactor loop is converting hotspots at tempo.
**Cadence verdict: steady; no intervention needed.** The next candidates will be
surfaced by the standard churn-hotspot triage cycle (see
`2026-11-20-churn-hotspot-triage.md` and `2026-12-12-track1-rescope-churn-hotspots.md`).

## 3. Known Dependabot long-tail (outside the pair — already triaged)

For completeness, the following individual/grouped Dependabot PRs remain open
but are **not** part of the recurring minor-patch pair the freshness invariant
guards. They are the long-tail already dispositioned in
[`2026-11-28-stale-pr-triage.md`](2026-11-28-stale-pr-triage.md); they are
listed here only so this snapshot is not mistaken for "all Dependabot PRs are
fresh":

| PR | Bump | Stack | Age | Prior disposition (2026-11-28) |
|----|------|-------|----:|--------------------------------|
| #4036 | compose-bom 2026.09.00 → 2026.12.00 | mobile-native (KMP) | ~4d | n/a (raised after that triage); CI currently red |
| #3449 | expo-status-bar 57 → 58 | frontend (RN/Expo) | ~32d | **Rebase → merge as Expo-58 group** |
| #3448 | expo-device 57 → 58 | frontend (RN/Expo) | ~32d | **Rebase → merge as Expo-58 group** |
| #3446 | expo-secure-store 57 → 58 | frontend (RN/Expo) | ~32d | **Rebase → merge as Expo-58 group** |
| #3443 | utoipa-swagger-ui 9 → 10 | backend (Rust) | ~32d | **Close** + tracked MSRV-1.88 migration task |

These do not count against the dependabot-pair freshness invariant and need no
new decision here — their actions already sit with the maintainer from the
2026-11-28 triage. #4036 (compose-bom) is the one newcomer: fresh enough by age
but CI-red, so it rolls into the same CI-health follow-up as #4110 rather than
the aging track.

## Summary for the maintainer

1. **Dependabot pair aging: PASS** — #4116 and #4110 are both ~1 day old
   (invariant: <3 days). Merge #4116 (green/clean) at will; look at #4110's 4
   failing jobs before the next weekly group run.
2. **Churn refactor cadence: STEADY** — #4099 and #4105 both merged 2026-12-13;
   the churn→refactor loop is keeping tempo.
3. **Long-tail unchanged** — the older Expo/utoipa Dependabot PRs and #4036
   keep their 2026-11-28 dispositions; no new decision.

> Scope note: every mutating step above (merge / close / rebase / CI fix) is
> left to the maintainer. This triage touches only `docs/process/triage/` and
> takes no GitHub action on the referenced PRs.

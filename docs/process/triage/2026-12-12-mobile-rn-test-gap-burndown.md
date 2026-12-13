# Mobile RN Test-Gap Burn-Down — Parallel Hardening Axis — 2026-12-12

Owner role: `pm-scrum-master` · Priority: low
Status: **note** — shepherds three just-merged mobile/frontend test-hardening
PRs into a single disposition and fixes the counter they map to.

This note records the first wave of a **mobile React-Native test-gap
burn-down** as a hardening axis that runs *parallel to*, and is deliberately
kept *separate from*, the Track 1 modules-under-watch decomposition counter.
It is a planning/tracking artifact only — no runtime code changes accompany it,
and backlog state under `.research/**` is intentionally left untouched.

## What merged (the three PRs)

All three landed on `dev` on 2026-12-11.

| PR | Title (short) | Touched | Nature |
|----|---------------|---------|--------|
| #4063 | offline-sync UI component tests | `frontend/apps/mobile/src/components/sync/{OfflineBanner,PendingSyncIndicator,SyncProgressToast,SyncStatusBadge}.test.tsx` | 4 new RN component test files on previously-zero-test sync widgets |
| #4047 | AnnouncementDetailScreen render + acknowledge tests | `frontend/apps/mobile/src/screens/announcements/AnnouncementDetailScreen.test.tsx` | 1 new RN screen test (render + auto-read/acknowledge path) |
| #4054 | vitest 4.1.11 → 5.1.2 bump | `frontend/apps/{accounting,admin,ppt,reality}-web/*`, `frontend/packages/*`, `pnpm-lock.yaml` | frontend web test-tooling modernization |

Accuracy note on #4054: the vitest 5 bump touches the **web** apps
(accounting-web, admin-web, ppt-web, reality-web) and the shared packages —
**not** `frontend/apps/mobile`, which runs on `jest-expo` (see CLAUDE.md
frontend matrix), so vitest never executes the RN suites above. It is included
here as the test-tooling leg of the same hardening wave (keeps the web runner
current so the shared packages the mobile app imports stay test-covered), but
it is a web-runner change, not itself a mobile RN test add. Do not count it as
mobile coverage.

## The scoping question

The dispatcher asked whether this burn-down should be captured by the **Track 1
modules-under-watch** counter. It should not. Track 1 has a single, measurable
Definition of Done — *an oversized backend-Rust module decomposed along a
domain seam with `just verify` kept green* (see
[`2026-12-12-track1-rescope-churn-hotspots.md`](2026-12-12-track1-rescope-churn-hotspots.md)
and [`2026-11-25-watch-module-decomposition.md`](2026-11-25-watch-module-decomposition.md)).
The six watch modules are all backend Rust god-files (~79–103 KB). Adding
tests to RN components/screens is neither a decomposition nor a backend-Rust
change, so it does not meet — and must not dilute — that DoD.

This is the same call already made twice:

- **2026-12-01** (`reconcile-sprint-status`, PR #3980): the mobile `App.tsx`
  navigation-seam extraction was ruled **outside** Track 1 — *"All six watch
  items are backend Rust modules … the file #3980 touched is the React Native
  mobile app shell, so it is NOT (and does not become) a watch item."*
- **2026-12-12** (`track1-rescope-churn-hotspots`): extending Track 1 / opening
  a "Track 1b" for non-oversize churn was explicitly **rejected** — *"a
  parallel track for non-oversize hotspots would blur Track 1's single,
  measurable DoD and create a lane with no exit criterion."*

Folding RN test adds into the modules-under-watch counter would repeat exactly
the error those two notes guarded against.

## Decision

**Record a parallel "mobile RN test-gap burn-down" hardening axis; do NOT move
the Track 1 modules-under-watch counter.**

1. **Track 1 counter is unchanged — stays `2/6`** (`reports`, `vote` done;
   `sso`, `financial`, `lease`, `llm_document` remain). None of #4063 / #4047 /
   #4054 decomposes a watch module, so by the Track 1 DoD no item moves — the
   same mapping discipline pm-tech-lead applied on 2026-11-28 (hardening PRs
   that land against, but do not decompose, a watch module do not advance the
   counter).

2. **The mobile RN test-gap burn-down is a documented parallel axis, not a new
   tracked workstream with its own counter.** Three already-merged test PRs
   with no enumerated remaining-work list is a *disposition*, not a workstream
   with a DoD — the same reason the 2026-12-12 rescope note refused to stand up
   Track 1b. Capturing it here (and in the sprint-status note for 2026-12-12)
   keeps the record honest without inventing a lane that has no exit criterion.

3. **Why it still matters.** RN screens/components historically ship without
   tests (the sync widgets were zero-test; the announcements detail screen had
   no render/acknowledge coverage). This wave is the start of closing that gap.
   If the research routine surfaces a *persistent, enumerable* set of untested
   high-risk RN surfaces, the right home is a **pm-frontend / pm-mobile
   coverage workstream** (owner `pm-frontend`, areas `frontend/apps/mobile/**`),
   not Track 1.

## Re-evaluation trigger

Promote this axis from a note to a tracked workstream (with its own
items_total / items_completed counter) only when all three hold:

- the research routine enumerates a concrete list of untested RN
  surfaces (not ad-hoc one-off adds),
- an owner (`pm-frontend` or `pm-mobile`) and a target date exist, and
- a measurable DoD is defined (e.g. "every `src/screens/**` screen has a
  render + primary-action test").

Until then it stays a documented parallel axis. It never enters the Track 1
modules-under-watch counter — that counter remains backend-Rust
oversize-decomposition only.

## Provenance

- Merged PRs #4063, #4047, #4054 (all merged to `dev` 2026-12-11).
- Sibling triage notes:
  [`2026-12-12-track1-rescope-churn-hotspots.md`](2026-12-12-track1-rescope-churn-hotspots.md)
  (Track 1 = oversize decomposition only; no Track 1b),
  [`2026-11-25-watch-module-decomposition.md`](2026-11-25-watch-module-decomposition.md)
  (per-module seam plan for Track 1).
- `_bmad-output/implementation-artifacts/sprint-status.yaml` →
  `current_sprint.workstreams.modules-under-watch` (counter held at 2/6) and the
  matching 2026-12-12 `current_sprint.notes` entry.

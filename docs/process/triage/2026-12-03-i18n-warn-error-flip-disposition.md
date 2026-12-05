# i18n warn→error Flip — Disposition & Draft Close-out — 2026-12-03

Owner role: `pm-scrum-master` · Priority: high

This note records the final disposition of the mobile React Native i18n
`warn → error` lint-gate flip and the two blocker drafts that were tracked as
its remaining promote-or-close items. It is a coordination/status artifact only —
no runtime code changes accompany it. It closes out the "T-7d flip countdown"
coordination task (snapshot dated 2026-12-01) and confirms that, as of the
authoring date, every tracked item is already resolved on `dev`.

## TL;DR

- The flip has **landed**. The `no-hardcoded-strings.grit` Biome plugin for the
  mobile app now emits at `severity="error"`; the warn-only migration sprint
  closed on **2026-12-01** (issue **#3584**).
- Both tracked blocker drafts are **dispositioned** — neither remains open:
  - **#3677** (hardcoded button labels) — **merged** 2026-11-25.
  - **#3676** (raw status untranslated) — **closed** 2026-11-25, superseded by
    **#3803** (merged); the still-valid 5-screen subset was promoted.
- No code action remains. This note is the deliverable.

## Background — what "the flip" is

The mobile app (`frontend/apps/mobile`) carries a repo-local Biome lint plugin,
`frontend/apps/mobile/biome-plugins/no-hardcoded-strings.grit`, that flags
user-facing English string literals which should be routed through
`react-i18next` `t(...)`. It covers two shapes, deliberately conservative to keep
false positives low:

1. Non-whitespace text nodes directly inside JSX elements (`<Text>Hello</Text>`).
2. String literals on a small allow-list of text-bearing JSX attributes
   (`placeholder`, `title`, `label`, `header`, `accessibilityLabel`,
   `accessibilityHint`).

The rule was introduced warn-only (PR #2842) so the existing backlog of hardcoded
strings would surface without breaking CI, giving the team a migration window to
route them through `t(...)`. The plan was to **flip it to `error`** once the
production backlog was cleared, so new hardcoded strings fail the gate.

## Flip status — LANDED (2026-12-01)

The severity flip is in `dev`:

- Commit `b95f67ed3` — _"flip mobile biome lint gate back to error (#3584)"_
  (PR #3994) changed both `register_diagnostic(... severity="warn")` call sites
  to `severity="error"`.
- The plugin header now reads: _"the warn-only migration sprint closed on
  2026-12-01 (issue #3584) with the production backlog cleared, so hardcoded
  user-facing strings now fail the gate."_

The gate is therefore live: hardcoded user-facing strings in non-test mobile
source now fail `biome check` (the plugin is scoped to exclude test files, where
fixtures and query a11y labels legitimately hardcode strings).

## Draft disposition

The flip countdown tracked two remaining mobile-RN i18n drafts. Both are now
closed out; the decision on each was **promote-or-close**, and both have been
actioned.

### #3677 — hardcoded RN button labels → `t(...)` — PROMOTED (merged)

- **Decision: promote.** Merged into `dev` on 2026-11-25
  (merge commit `2598047d`).
- Routed hardcoded button labels through `t(key, { defaultValue })` (object-form,
  honored by the jest-expo test mock) in `TourOverlay`, `ContextualHelp`,
  `MetersScreen`, and `DocumentDetailScreen`; added `common.previous`,
  `documents.open`, `documents.opening` to all six locales (en, sk, cs, de, pl,
  hu) and reused existing keys elsewhere.
- Emoji-only glyph "buttons" (📷, 🖼️, ↑, ↓) are icons, not translatable text, and
  were correctly left as-is.

### #3676 — raw status enum values untranslated → `t(...)` — CLOSED, superseded by #3803

- **Decision: close + promote the still-valid subset.** Closed unmerged on
  2026-11-25; its usable work was re-landed via **#3803** (merged 2026-11-25).
- **Why closed rather than merged:** the branch had diverged from `dev` with no
  viable mechanical rebase (rebase attempts across 2026-11-21 → 2026-11-24
  reported hundreds of non-mechanical conflicts spanning backend crates, KMP,
  docs and `.research/**` state; the branch shared no clean ancestor path).
- **Semantic collision on faults:** `dev` had independently localized the
  `FaultsListScreen` status badge using a **flat** `statusLabelKey[fault.status]`
  lookup map over an expanded 8-value `FaultStatus` enum, backed by its own
  regression test. #3676 used a **nested** `` t(`faults.status.${fault.status}`) ``
  convention over 4 values with a competing test. A single render site can satisfy
  only one convention, so re-applying #3676's faults change would have regressed
  `dev`. The faults change was therefore **dropped**.
- **What was promoted (#3803):** the raw-status localization for the five other
  screens plus locale additions — `BuildingsScreen`, `VotingScreen`,
  `LeasesScreen`, `AnnouncementDetailScreen`, `OutageDetailScreen` — rebased
  cleanly onto `dev`.

## Verification — gate state on current `dev`

All status renderers tracked by #3676/#3803 now resolve through `t(...)` on `dev`:

| Screen | Render site |
|--------|-------------|
| `FaultsListScreen` | `t(statusLabelKey[fault.status])` (dev's flat-map convention) |
| `BuildingsScreen` | `` t(`buildings.status.${building.status}`) `` |
| `AnnouncementDetailScreen` | `` t(`announcements.status.${announcement.status}`) `` |
| `LeasesScreen` | `` t(`leases.status.${lease.status}`) `` |
| `VotingScreen` | `` t(`voting.status.${vote.status}`) `` |
| `OutageDetailScreen` | `` t(`outages.status.${outage.status}`) `` |

No raw-enum or `.replace('_', ' ')` status rendering remains in these screens.

## Outcome

- **Flip:** landed (warn→error, 2026-12-01, #3584 / #3994).
- **#3677:** promoted (merged).
- **#3676:** closed, superseded by #3803 (merged).
- **Remaining action:** none. The promote-or-close coordination item is complete.

## Follow-ups (optional, not blocking)

- Future hardcoded-string findings surfaced by the now-`error` gate should be
  filed as ordinary code-review findings and fixed in-place; there is no longer a
  warn-only grace window.
- If the `no-hardcoded-strings.grit` allow-list of text-bearing attributes needs
  to grow (e.g. new custom text components), extend the plugin rather than
  re-introducing a warn tier.

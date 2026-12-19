# Churn-Hotspot Decomposition Schedule — 2026-12-19

Owner role: `pm-scrum-master` · Priority: medium

This note **schedules decomposition work** for the three churn hotspots the
research dispatcher flagged this cycle — `PortfolioListPage.tsx` (ppt-web),
`saved_search_alerts.rs` (reality-server), and `for-agents/page.tsx`
(reality-web). For each it applies the Track 1 scoping test, and — where the
remedy *is* a decomposition — names the natural seams, the guard tests that
must be green before and after the move, the delivery owner, and the sequence.
Every scheduled split is **behavior-preserving** and must keep `just verify`
green; the split is the *only* change in its PR.

Like its sibling triage notes
([`2026-11-20-churn-hotspot-triage.md`](2026-11-20-churn-hotspot-triage.md),
[`2026-11-25-watch-module-decomposition.md`](2026-11-25-watch-module-decomposition.md),
[`2026-12-12-track1-rescope-churn-hotspots.md`](2026-12-12-track1-rescope-churn-hotspots.md)),
this is a **planning artifact only** — no runtime code changes accompany it, and
backlog state under `.research/**` is intentionally left untouched.

## The scoping test (from 2026-12-12)

A file is scheduled for decomposition **only if the right remedy for its churn
is a structural split along a domain/section seam.** That holds when the churn
cost is *editing friction* — a file that bundles several independent concerns so
every change has to read past and append to the rest. Churn from feature
build-out, a correctness/security sweep, or fan-out from a small central
dependency is **not** fixed by splitting, and such a file is documented-and-
accepted instead (its behaviorally-risky slice, if any, routes to the
characterization-test framework of the 2026-11-20 triage).

Unlike the backend watch list (the ~2.2k+ LoC oversize bar), these three are
**frontend page components and a worker service** in the 195–442 LoC band. The
bar here is therefore *concern-mixing*, not raw size: a page that interleaves
data-shaping, aggregation, and four unrelated presentational sections in one
module is the frontend analogue of a god-route, even at 350 lines.

## The three flagged hotspots (real paths + scoping test applied)

Churn figures are 30-day commit counts on `dev`; LoC current on `dev`.

| # | Real path | Churn (30d / all) | LoC | Remedy | Decision |
|---|-----------|:-----------------:|----:|--------|----------|
| 1 | `frontend/apps/reality-web/src/app/[locale]/for-agents/page.tsx` | 2 / 5 | 351 | **Decompose** (section seams) | **Schedule** |
| 2 | `frontend/apps/ppt-web/src/features/portfolio-performance/pages/PortfolioListPage.tsx` | 1 / 2 | 195 | **Decompose** (data/view seam) | **Schedule** |
| 3 | `backend/servers/reality-server/src/services/saved_search_alerts.rs` | 2 / 7 | 442 | — (already factored) | **Accept + document** |

## 1. `for-agents/page.tsx` — Decompose (section seams) · owner `pm-frontend`

**Classification: Decompose.** One 351-LoC default export that renders four
independent marketing sections — **Hero**, **Features grid**, **Pricing**, and
the **CTA band** — each carrying large inline `style` objects. The churn is
editing friction: any copy, layout, or pricing-card change has to scroll through
the whole page, and the two open `TODO: replace … with @ppt/ui-kit/Card` markers
(lines 18, 190) will each touch a section buried mid-file. This is the clearest
decomposition candidate of the three.

Split into section components behind the existing `for-agents/` folder, keeping
`page.tsx` as a thin composition root. Keep the data source (`./_mock.ts`
`FEATURES` / `PRICING`) and the `useTranslations('pages.forAgents')` call shape
unchanged so no copy or locale wiring moves:

- `for-agents/_sections/Hero.tsx` — hero band + the two in-page anchor CTAs.
- `for-agents/_sections/FeatureGrid.tsx` — maps `FEATURES`, one card per entry.
- `for-agents/_sections/PricingCards.tsx` — maps `PRICING`, including the
  `t.raw(plan.featuresKey)` feature list and the highlighted-plan branch.
- `for-agents/_sections/CtaBand.tsx` — closing CTA.
- Lift the repeated inline style objects into a co-located `styles.ts` (or
  `const`s per section) so the split removes duplication rather than copying it.

**Guard (already present — no new test needed):**
`src/i18n/for-agents-messages.test.ts` pins that every `pages.forAgents.*` key
the page reads resolves across `sk/cs/de/en/pl/hu`. Because the split moves JSX
but not keys, that guard plus `just verify`'s typecheck is the behavior proof.
The screen-map `docs/screens/reality/for-agents.md` must have its Agent Log
updated per the Screen-Map protocol when the split lands (no `buildStatus`
change — this is a refactor).

## 2. `PortfolioListPage.tsx` — Decompose (data/view seam) · owner `pm-frontend`

**Classification: Decompose.** At 195 LoC this is the smallest of the three, but
it mixes three concerns that each churn independently: (a) the Decimal-at-the-
edge adapters (`num`, `optNum`, `mapPortfolio` — api-server serializes
`rust_decimal` as strings), (b) the active-portfolio aggregate stats reducer +
`formatCurrency`, and (c) a four-block JSX render (header, summary-stats panel,
show-inactive filter, grid + empty state). The seam is **data-shaping vs.
presentation**; the split is small and high-leverage because the mapping/stats
logic is the part most likely to change as the Epic 144 analytics surface grows.

- Extract (a) + (b) into a `usePortfolioList()` hook (or a pure
  `lib/mapPortfolio.ts` + `lib/portfolioStats.ts`) that returns
  `{ portfolios, filteredPortfolios, totalStats, formatCurrency, query }`.
- Extract the summary-stats panel and the empty-state into presentational
  components under the **existing** `portfolio-performance/components/` barrel
  (`PortfolioSummaryStats.tsx`, `PortfolioListEmptyState.tsx`) — do **not** add
  a new folder; reuse `components/index.ts`.
- `PortfolioListPage.tsx` becomes the thin page: call the hook, render
  loading/error/content. Keep the `PortfolioListPageProps` contract
  (`onSelectPortfolio`, `onCreatePortfolio`) identical so no caller changes.

**Guard (already present — no new test needed):**
`pages/PortfolioListPage.test.tsx` and `components/PortfolioCard.test.tsx` cover
the render and card paths. If the extracted stats reducer is moved to a pure
module, add one tiny unit test for `portfolioStats` (active-only sum) as a cheap
pin — otherwise the existing page test is the guard. Behavior-preserving.

## 3. `saved_search_alerts.rs` — Accept + document (do NOT schedule a split)

**Classification: not a decomposition candidate.** This file is **already
well-factored**, so scheduling a split would add indirection without removing
friction — the opposite of the Track 1 DoD. Concretely:

- The behaviorally-risky logic is **already extracted into pure, unit-tested
  helpers**: `classify_batch` (the cap-induced data-loss fix), `is_due`, and
  `min_match_interval`, each covered by the in-file `cadence_tests` and
  `cap_dataloss_tests` modules (~100 LoC of tests, lines 339–442).
- The worker itself is one cohesive concern — `SavedSearchAlertWorker` with a
  single `run_once` poll pass — plus a small config struct. At 442 LoC with the
  tests included, the non-test body is ~300 LoC. That is below any oversize bar
  and reads top-to-bottom as one unit.
- The sibling concerns that *could* have bloated it were already split out:
  favorite price-drop delivery lives in `services::favorite_alerts` (per the
  module header, lines 34–36) and the queue drainer in
  `services::search_alert_drainer`. The domain seams are already module
  boundaries.

**Churn cause:** feature build-out and a correctness fix, not structural debt —
Story 16.3 cadence (`alert_frequency`) and the #983 cap-induced data-loss
regression fix. That churn is *expected* and already landed; it is pinned by the
two in-file test modules plus the external suites
`tests/suites/saved_searches_{authz,happy_path}_tests.rs`. No action.

**Re-evaluation trigger:** schedule a split only if `run_once` grows a second
independent matching mode (e.g. an email/push drainer merged back in, which the
header explicitly defers) **and** the file crosses ~700 LoC of non-test body.
Until then, accept the churn.

## Suggested sequencing

1. **`for-agents/page.tsx`** (owner `pm-frontend`) — highest editing friction,
   guard test already present, unblocks the two `@ppt/ui-kit/Card` TODOs. One PR.
2. **`PortfolioListPage.tsx`** (owner `pm-frontend`) — small, high-leverage
   data/view seam; reuses the existing components barrel. One PR, after (1) so
   the two reality-web/ppt-web splits don't share a review window.
3. **`saved_search_alerts.rs`** — no PR. Disposition recorded above; revisit
   only on the re-evaluation trigger.

Each scheduled PR: behavior-preserving, `just verify` green, split-only diff,
scoped to `pm-frontend`'s owner areas. Deliver one hotspot per PR (never bundle
the reality-web and ppt-web splits) so each stays reviewable and independently
revertible.

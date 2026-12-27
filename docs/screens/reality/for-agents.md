---
id: reality/for-agents
name: For Agents
product: reality
implementations:
  reality-web:
    component: ForAgentsPage
    buildStatus: in-progress
    redesignStatus: in-progress
    apiStatus: n/a
  mobile-native:
    component: MAgents
    buildStatus: in-progress
    redesignStatus: in-progress
    apiStatus: n/a
relatedScreens:
  - id: reality/home
    rel: parent
  - id: reality/agency-dashboard
    rel: child
sharedComponents:
  - portal-header
  - portal-footer
  - feature-grid
  - pricing-table
  - cta-band
designSources:
  - adapter: claude-design
    file: guest-registration-v2-design-system/project/pages/for-agents.html
    frame: for-agents-marketing
  - adapter: claude-design
    file: guest-registration-v2-design-system/project/pages/mobile-new-pages.html
    frame: MAgents (KMP)
useCases:
  - UC-49
endpoints: []
epics: []
diagrams: []
owner: reality-frontend
---

## Functionality Checklist

<!-- tag with [w] / [m] / [w,m] / [-] -->

### Hero
- [ ] [w,m] H1 "Profesionálne nástroje, jeden dashboard, žiadne kompromisy s overením." + lede + "Začať" primary CTA → registration / `reality/agency-dashboard` (onboarding empty state)

### Čo dostanete (What you get)
- [ ] [w,m] H2 + 6-cell feature grid (icon + title + 1-line description): Multi-agent dashboard · Listings management · Branding · CSV/XML import · Analytics · Verified-agency badge

### Cenník (Pricing)
- [ ] [w,m] H2 + 3-column pricing table: Solo (€29/mes · 5 inzerátov) · Tím (€89/mes · 25 inzerátov) · Enterprise (custom)
- [ ] [w,m] Compare-features rows below cards

### Customer logos / case studies
- [ ] [w,m] Optional band: 6 agency logos that use the platform + 1 testimonial quote

### CTA band
- [ ] [w,m] Bottom card: "Pripravený začať?" + Try-free + Contact-sales CTAs

### Footer
- [ ] [w] Standard footer; [m] System bottom-nav

## States

- **Default**: marketing page only — static content, rendered as a React Server Component (no page-level client JS bundle)
- **Loading**: not applicable (SSR/SSG)
- **Error**: 404 fallback only
- **Degraded catalog**: a missing/misconfigured plan-feature message (`t.raw(plan.featuresKey)` resolving to a non-array) renders the affected pricing card with an empty feature bullet list instead of crashing the page — the card title/price still show.

## Notes

### Broader context

UC-49 agency acquisition funnel. This is the public-facing marketing page; the actual agency tools live behind auth at `reality/agency-dashboard`. CTA conversion drives B2B revenue.

### Specific (recent)

- All user-visible copy is localized via the next-intl `pages.forAgents.*` catalog across all six portal locales (sk/cs/de/en/pl/hu); `_mock.ts` now holds only the locale-independent skeleton (ids, icons, numeric prices, layout flags) and message-key references. Plan feature bullet lists are read via `t.raw` and guarded with `Array.isArray(...)` before `.map` (next-intl types `t.raw` as `unknown`; a missing message resolves to a non-array and would otherwise crash render) — falls back to an empty bullet list. Parity is guarded by `src/i18n/for-agents-messages.test.ts`; the non-array guard is regression-tested by `src/app/[locale]/for-agents/page.pricing-guard.test.tsx`.
- `ForAgentsPage` is a React Server Component — no `'use client'` directive. It uses only server-safe primitives: next-intl's isomorphic `useTranslations`/`t.raw` (RSC-compatible under next-intl v4), plain `<a href="#…">` hash anchors (no handlers), and the next-intl `Link` from `@/i18n`. `Header`/`Footer` (`@/components/ui`) are themselves `'use client'` and render fine as children of the server page. Net effect: SSR with no page-level client bundle. Pattern matches the other server-rendered reality-web pages (inquiries, listings, favorites, saved-searches, agency/import).
- Pricing in EUR; show local currency for CZ (CZK) and AT (EUR same) based on locale.
- "Verified-agency badge" feature links to `reality/security` (the trust angle).
- Customer logos must have written permission per logo (legal); if not, omit or use category placeholders.

## Agent Log

<!-- newest entries on top -->

- 2026-12-24 — agent: sync w/ PR #4231 — for-agents landing now renders as a React Server Component (dropped `'use client'`); page uses only server-safe primitives (isomorphic `useTranslations`/`t.raw`, hash anchors, next-intl `Link`), so no interactive piece needed extraction. SSR with no page-level client bundle. Updated "Default" state + Specific notes. buildStatus/apiStatus unchanged (refactor — still in-progress / n/a).
- 2026-12-23 — agent: sync w/ PR #4230 — pricing cards now guard `t.raw(plan.featuresKey)` with `Array.isArray(...)` and degrade to an empty feature list on a missing/misconfigured catalog entry instead of crashing render; added `page.pricing-guard.test.tsx` regression test. Added "Degraded catalog" state. buildStatus/apiStatus unchanged (bug fix — still in-progress / n/a).
- 2026-12-19 — agent: sync w/ PR #4190 — for-agents landing fully localized via next-intl `pages.forAgents.*` (sk/cs/de/en/pl/hu); `_mock.ts` reduced to locale-independent skeleton + key refs; coverage guard `for-agents-messages.test.ts` added. buildStatus/apiStatus unchanged (still in-progress / n/a).
- 2026-12-08 — agent: pricing-card CTAs (no handler) now link to /auth/register; contact CTA uses locale-aware Link
- 2026-05-09 — agent: bootstrapped from bundle (pages/for-agents.html + mobile-new-pages.html MAgents frame); UC-49; child agency-dashboard

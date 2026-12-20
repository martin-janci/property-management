---
id: reality/realtor
name: Realtor Dashboard
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/realtor"
    component: RealtorPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: stub
endpoints: []
relatedScreens: []
sharedComponents:
  - next-intl
diagrams: []
useCases:
  - UC-51
epics: []
designSources: []
owner: reality-frontend
---

# Realtor Dashboard

Hub landing for an individual realtor (UC-51). The hero greets the signed-in
realtor and renders `listingsSummary` — worded "You have {count} active
listings." in every locale — above a card grid linking to the realtor's
profile, listings, new-listing form and analytics.

## Notes

### Specific (recent)
- Internal navigation uses the locale-aware `Link` from `@/i18n/routing` (next-intl `createNavigation`), not raw `next/link` — `next/link` drops the `/[locale]` prefix for non-default-locale (sk/cs/de) users (PR #4222).
- 2026-12-19 — the hub greeting's "active listings" count now scopes its query to active listings only: `useMyListings({ status: 'active', limit: 1 })` (PR #4181, UC-51). Previously the query ran unfiltered, so `total` counted every status (draft, pending, sold, rented, withdrawn) and the "active listings" label mislabelled that grand total. A `page.test.tsx` regression pins the `status: 'active'` filter and asserts the rendered summary. No endpoint change — `useMyListings` still reads `/my/listings`; `apiStatus` stays `stub`.
- 2026-05-18 — audit: stub created from `frontend/apps/reality-web/src/app/[locale]/realtor/page.tsx`.

## Agent Log
- 2026-12-20 — agent: swapped `next/link` → locale-aware `Link` from `@/i18n/routing` (PR #4222) so internal hrefs preserve the active `/[locale]` segment under next-intl `localePrefix: 'as-needed'`; presentation-only, no API/build change.
- 2026-12-19 — agent: reconcile screen-map drift from PR #4181 (scope realtor hub count to active listings). Documented the `status: 'active'` filter + `page.test.tsx` regression; corrected `component` to the actual export `RealtorPage` (was `RealtorDashboardPage`); recorded UC-51 in useCases. Presentation/query-scope fix only — buildStatus/apiStatus unchanged (shipped/stub).
- 2026-05-18 — agent: created stub for unmapped route.

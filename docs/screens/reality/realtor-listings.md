---
id: reality/realtor-listings
name: Realtor Listings
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/realtor/listings"
    component: RealtorListingsPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: stub
endpoints: []
relatedScreens:
  - id: reality/realtor
    rel: parent
sharedComponents:
  - next-intl
diagrams: []
useCases: []
epics: []
designSources: []
owner: reality-frontend
---

# Realtor Listings

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

## Notes

### Specific (recent)
- Internal navigation uses the locale-aware `Link` from `@/i18n/routing` (next-intl `createNavigation`), not raw `next/link` — `next/link` drops the `/[locale]` prefix for non-default-locale (sk/cs/de) users (PR #4222).
- 2026-05-18 — audit: stub created from `frontend/apps/reality-web/src/app/[locale]/realtor/listings/page.tsx`.

## Agent Log
- 2026-12-20 — agent: swapped `next/link` → locale-aware `Link` from `@/i18n/routing` (PR #4222) so internal hrefs preserve the active `/[locale]` segment under next-intl `localePrefix: 'as-needed'`; presentation-only, no API/build change.
- 2026-11-20 — agent: reality-api-client `useMyListings` now reads `/my/listings` (was non-existent `/realtors/me/listings`).
- 2026-05-18 — agent: created stub for unmapped route.

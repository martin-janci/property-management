---
id: reality/account-profile
name: Account Profile
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/account/profile"
    component: AccountProfilePage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: stub
endpoints: []
relatedScreens:
  - id: reality/account
    rel: parent
sharedComponents:
  - next-intl
diagrams: []
useCases: []
epics: []
designSources: []
owner: reality-frontend
---

# Account Profile

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

Note: a separate `reality/profile` screen-map exists; this one is specifically `/account/profile` (account-management variant) — disambiguate with humans later.

## Notes

### Specific (recent)
- Internal navigation uses the locale-aware `Link` from `@/i18n/routing` (next-intl `createNavigation`), not raw `next/link` — `next/link` drops the `/[locale]` prefix for non-default-locale (sk/cs/de) users (PR #4222).
- 2026-05-18 — audit: stub created from `frontend/apps/reality-web/src/app/[locale]/account/profile/page.tsx`.

## Agent Log
- 2026-12-20 — agent: swapped `next/link` → locale-aware `Link` from `@/i18n/routing` (PR #4222) so internal hrefs preserve the active `/[locale]` segment under next-intl `localePrefix: 'as-needed'`; presentation-only, no API/build change.
- 2026-05-18 — agent: created stub for unmapped route.

---
id: reality/forbidden
name: Forbidden (Reality Portal)
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/forbidden"
    component: ForbiddenPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: n/a
endpoints: []
relatedScreens: []
sharedComponents:
  - next-intl
diagrams: []
useCases: []
epics: []
designSources: []
owner: reality-frontend
---

# Forbidden (Reality Portal)

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

## Notes

### Specific (recent)
- Internal navigation uses the locale-aware `Link` from `@/i18n/routing` (next-intl `createNavigation`), not raw `next/link` — `next/link` drops the `/[locale]` prefix for non-default-locale (sk/cs/de) users (PR #4222).
- 2026-05-18 — audit: stub created from `frontend/apps/reality-web/src/app/[locale]/forbidden/page.tsx`.

## Agent Log
- 2026-12-20 — agent: swapped `next/link` → locale-aware `Link` from `@/i18n/routing` (PR #4222) so internal hrefs preserve the active `/[locale]` segment under next-intl `localePrefix: 'as-needed'`; presentation-only, no API/build change.
- 2026-05-18 — agent: created stub for unmapped route.

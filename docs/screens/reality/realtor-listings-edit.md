---
id: reality/realtor-listings-edit
name: Realtor Edit Listing
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/realtor/listings/[id]/edit"
    component: RealtorListingEditPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: stub
endpoints: []
relatedScreens:
  - id: reality/realtor-listings
    rel: parent
sharedComponents: []
diagrams: []
useCases: []
epics: []
designSources: []
owner: reality-frontend
---

# Realtor Edit Listing

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

Note: an existing `reality/listing-edit` screen-map may overlap. Humans should reconcile whether one entry should cover the realtor edit route.

## Notes

### Specific (recent)
- 2026-12-24 — i18n: the page is fully internationalized. Chrome strings route through `useTranslations('pages.realtorListingEdit')`; the form body is delegated to the shared `<ListingForm>` component (`listingForm` namespace); API errors surface via `useRealtorErrorMessage` (`realtor.*` keys). All six locale catalogs (sk/cs/de/en/pl/hu) are complete. A regression guard — `page.i18n.test.tsx` — landed via PR #4232 (merged 2026-12-20) so the resolved state cannot silently regress to hardcoded Slovak copy shown to cs/de/en/pl/hu visitors.
- 2026-05-18 — audit: stub created from `frontend/apps/reality-web/src/app/[locale]/realtor/listings/[id]/edit/page.tsx`.

## Agent Log
- 2026-12-24 — agent: reconciled screen-map drift from PR #4232 (realtor listing-edit i18n). Documented the next-intl wiring, shared `<ListingForm>` delegation, and the new `page.i18n.test.tsx` regression guard. No frontmatter outcome change: `buildStatus` was already `shipped`, and `apiStatus` stays `stub` — PR #4232 was i18n-only and touched no API wiring.
- 2026-05-18 — agent: created stub for unmapped route.

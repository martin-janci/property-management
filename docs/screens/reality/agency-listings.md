---
id: reality/agency-listings
name: Agency Listings
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/agency/listings"
    component: AgencyListingsPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: stub
endpoints: []
relatedScreens:
  - id: reality/agency-dashboard
    rel: parent
sharedComponents: []
diagrams: []
useCases: []
epics: []
designSources: []
owner: reality-frontend
---

# Agency Listings

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

## Notes

### Specific (recent)
- 2026-05-18 — audit: stub created from `frontend/apps/reality-web/src/app/[locale]/agency/listings/page.tsx`.

## Agent Log
- 2026-12-16 — agent: parallel-review-round2 — create/edit links point to existing `/realtor/listings/*` routes; agency pages wrapped in ProtectedRoute.
- 2026-11-20 — agent: `GET /agencies/{id}/listings` (active members' listings + `realtor_listings` assignments, status/realtor filter, paging) backs `useAgencyListings`.
- 2026-11-20 — agent: reality-api-client: agency-wide listings have no server route; hook rejects with NotAvailableError.
- 2026-05-18 — agent: created stub for unmapped route.

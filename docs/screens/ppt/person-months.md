---
id: ppt/person-months
name: Person-months
product: ppt
implementations:
  ppt-web:
    route: "/buildings/:buildingId/person-months"
    component: PersonMonthsPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: complete
  mobile:
    component: PersonMonthsScreen
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: complete
endpoints: []
relatedScreens:
  - id: ppt/buildings-detail
    rel: parent
sharedComponents: []
diagrams: []
useCases:
  - UC-10
epics:
  - Epic-3
designSources: []
owner: pm-frontend
---

# Person-months

Person-month tracking (resident counts per unit/month, used for shared-utility
billing). Wired into ppt-web `AppRoutes.tsx` by BIT-190 (Epic 3, Story 3.5). The
`features/person-months/` pages were already built but unrouted and had no
api-client; this work authored the `@ppt/api-client` person-months module
(unit + building endpoints incl. `calculate`) and the route group that wires the
pages to it.

## Routes

- `/buildings/:buildingId/person-months` — `PersonMonthsPage`: building-level
  summary, one card per unit for the selected year/month.
- `/buildings/:buildingId/person-months/bulk` — `BulkEntryPage`: enter counts for
  every unit in one period, submitted via the `/person-months/bulk` endpoint.
- `/buildings/:buildingId/units/:unitId/person-months` — `UnitPersonMonthsPage`:
  per-unit history + yearly summary chart, with per-entry delete.
- `/buildings/:buildingId/units/:unitId/person-months/edit/:year/:month` —
  `EditPersonMonthPage`: add/edit a single entry (upsert). When no entry exists
  for the period, the count is pre-populated from the unit's resident history via
  the `calculate` endpoint (Story 3.5 auto-suggest).

Reachable from the building detail page via a "Person-months" quick link.

## States

- **Loading**: spinners while building/units/entries queries are in flight.
- **Empty**: units with no entry render a card with count 0; unit history shows
  an empty-state when a year has no entries.
- **Error**: mutations surface failures via toast; the bulk results panel lists
  per-unit failures returned by the backend. A failed `/units` load on the
  building-summary and bulk-entry routes renders an `ErrorState` with a retry
  (not an empty unit list), so a request failure is distinguishable from a
  building that genuinely has no units. The unit-detail/edit routes use units
  only for a display label and keep their own primary queries.

## Notes

### Specific (recent)
- **Endpoints not catalogued**: the person-months endpoints have no `operationId`
  in `@ppt/sitemap`, so `endpoints: []` keeps `/screens validate` green; the URLs
  are: `GET|POST /api/v1/buildings/{building_id}/person-months[/bulk|/summary]`
  and `GET|POST|PUT|DELETE /api/v1/buildings/{building_id}/units/{unit_id}/person-months[/{id}|/yearly|/calculate]`.
  Reference the operationIds here once the sitemap catalogue is extended.
- 2026-06-22 — BIT-190: authored `@ppt/api-client/person-months` (api + hooks +
  types), added the `person-months` route group, mounted it in `AppRoutes.tsx`,
  and added a building-detail entry point. Building-level views also list units
  via `/api/v1/units?buildingId=` because the person-months endpoints only return
  units that already have an entry.

## Agent Log
- 2026-12-16 — agent: parallel-review-round2 — bulk entry no longer submits the initial month's counts for a different period; only edited units are saved when counts are not loaded.
- 2026-11-30 — agent: screen-map drift reconcile for PR #3950 — `useBuildingUnits` now returns `isError`/`error`/`refetch`; the building-summary (`PersonMonthsPage`) and bulk-entry (`BulkEntryPage`) routes render an `ErrorState` with retry on a failed `/units` load instead of a silent empty unit list (empty-dropdown symptom, via 5xx / network drop / unrecoverable 401). Unit-detail/edit routes unchanged (units are a label only). Updated the Error state notes; buildStatus/apiStatus unchanged (shipped/complete). No code change.
- 2026-11-25 — agent: UC-10 follow-up test/i18n hardening — added a mobile i18n test asserting the `personMonths.submissionStatus.{pending,rejected}` badge keys resolve in every locale (previously used by `PersonMonthsScreen` but unverified), and a backend `person_month_submissions` suite case covering the uncovered submission-validation/review branches (`NOTE_TOO_LONG`, far-past `INVALID_PERIOD`, unknown `INVALID_STATUS` review filter, and approve-after-reject `409`). No behaviour change; status unchanged.
- 2026-11-25 — agent: visibility (Martin's decision): non-managers read person counts only for a unit they currently live in (`unit_residents.end_date IS NULL`); building-wide reads (`GET /buildings/{b}/person-months`, `/summary`) are manager-only (403). ppt-web building route and its link on the building detail page are manager-only.
- 2026-11-24 — agent: resident submissions (Martin's decision, option B): residents report a count per month in mobile (`POST /buildings/{b}/units/{u}/person-months/submissions`), managers approve/reject on the building page panel (`GET/POST /buildings/{b}/person-months/submissions[/{id}/approve|reject]`); approval writes `person_months`. New table `person_month_submissions` (migration 00250).
- 2026-11-23 — agent: mobile `PersonMonthsScreen` moved off mock data to a read-only view: unit from `GET /users/me/units`, rows from `GET /buildings/{b}/units/{u}/person-months?year=`, year switcher, unit chips for multi-unit residents; edit/bulk controls removed (writes are manager-only).
- 2026-11-04 — agent: bulk entry (`/buildings/:buildingId/person-months/bulk`): counts not edited fall back to the unit's value, so units that load after mount no longer fail "must be 0 or more"; month names come from `Intl.DateTimeFormat` (R3 #23). Status unchanged.

- 2026-11-04 — agent: r3-nav-roles — bulk entry and per-unit edit routes are manager-gated; summary/unit pages are read-only for residents (audit r3 #14). Backend still only checks org membership on upsert/bulk.
- 2026-07-13 — agent: gap-screens-normalize-frontmatter — normalized story-id-style epic ref(s) Epic-3-5 → Epic-3 (strip story suffix); /screens validate clean.
- 2026-06-22 — FrontendEngineer: created on route+api-client wiring (BIT-190).
- 2026-07-09 — agent: linked UC-10 (Person-Months, docs/use-cases.md) in useCases frontmatter (gap-screens-link-uc-10).

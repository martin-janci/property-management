---
id: ppt/rentals-dashboard
name: Short-Term Rentals Dashboard
product: ppt
implementations:
  ppt-web:
    route: "/rentals"
    component: RentalsDashboardPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: partial
endpoints: []
relatedScreens:
  - id: ppt/settings-integrations
    rel: sibling
sharedComponents: []
diagrams: []
useCases:
  - UC-29
  - UC-30
epics:
  - Epic-18
designSources: []
owner: pm-frontend
---

# Short-Term Rentals Dashboard

Manager-facing home for the Short-Term Rental Integration feature (Epic 18,
UC-29 Short-term Rental Management + UC-30 Guest Registration System). The
`/rentals` dashboard surfaces reservation statistics, upcoming/active bookings,
and platform-connection health, and links out to the rest of the rentals
feature. It is the canonical screen-map anchor for UC-29 — the
`ppt/settings-integrations` screen only carries the Airbnb OAuth connect flow
(UC-29.1 / UC-29.2), while the day-to-day rental management lives here.

The rentals feature (route group `frontend/apps/ppt-web/src/routes/groups/rentals.tsx`)
owns these routes, all rendered by pages under
`frontend/apps/ppt-web/src/features/rentals/`:

- `/rentals` — `RentalsDashboardPage` (stats, upcoming/active bookings, connection health)
- `/rentals/connections` — `PlatformConnectionsPage` (UC-29.1/29.2 connect, UC-29.3 sync)
- `/rentals/bookings` — `BookingsPage` (reservation list + filters)
- `/rentals/bookings/:bookingId` — `BookingDetailPage` (UC-29.9/29.10 check-in/out)
- `/rentals/calendar` — `CalendarPage` (UC-29.4 reservation calendar)
- `/rentals/guests` — `GuestRegistrationPage` (UC-29.5 + UC-30 guest registration)
- `/rentals/reports` — `TaxReportPage` (UC-29.13/29.14/29.15 statistics + tax export)

Rentals calls go through the hand-written `@ppt/api-client` rentals module
(`frontend/packages/api-client/src/rentals/`) against the real
`/api/v1/rentals` routes (the TypeSpec `rentalsApi*` SDK targets routes the
server never implemented):
- `listRentalBookings`, `getRentalBookingWithGuests`, `createRentalBooking`, `updateRentalBooking`, `updateRentalBookingStatus` — bookings
- `listRentalGuests`, `createRentalGuest`, `updateRentalGuest`, `registerRentalGuest`, `deleteRentalGuest` — guests
- `listRentalConnections`, `createRentalConnection`, `getRentalConnection`, `updateRentalConnection`, `deleteRentalConnection` — platform connections; `syncAirbnb` / `syncBooking` — org-wide channel sync; `getRentalStatistics` — dashboard
- `getRentalCalendar`, `checkRentalAvailability`, `createRentalCalendarBlock`, `deleteRentalCalendarBlock` — calendar
- `listRentalReports`, `previewRentalReport`, `createRentalReport`, `submitRentalReport` — daňový výkaz
- `listRentalBuildings` + `listRentalBuildingUnits` (`GET /buildings?organization_id=…`,
  `GET /buildings/{id}/units`) — building/unit pickers on calendar, bookings, connections, reports

## Notes

### Specific (recent)
- 2026-12-12 — **connections + guests lists now surface a load-error state (PR #3999).**
  `/rentals/connections` (`PlatformConnectionsPage`) and `/rentals/guests`
  (`GuestRegistrationPage`) previously destructured only `{ data, isLoading }`
  from their list queries (`listRentalConnections` / `listRentalGuests`), so a
  failed load silently fell through to the empty state ("No Platform
  Connections" / "All Guests Registered") with nothing telling the user the
  load failed. Both route wrappers in `groups/rentals.tsx` now thread
  `isError` + `onRetry={() => refetch()}` into the page, which renders a
  `role="alert"` message plus a Retry button — the same error pattern already
  used by `RentalsDashboardPage`, `BookingsPage` and `CalendarPage`. New i18n
  keys `rentals.connections.loadFailed` ("Failed to load platform connections")
  and `rentals.guests.loadFailed` ("Failed to load guest registrations") added
  in all six locales (en/sk/cs/de/pl/hu). Tests:
  `pages/PlatformConnectionsPage.test.tsx`, `pages/GuestRegistrationPage.test.tsx`.
  `buildStatus`/`apiStatus` unchanged — robustness/UX only, no surface change.
- 2026-11-05 — **routes are `/rentals/*`, not `/bookings/*` — do not "fix" this.**
  The rentals UI routes live under `/rentals` (dashboard, `/connections`,
  `/bookings`, `/bookings/:bookingId`, `/calendar`, `/guests`, `/reports`) and
  have not moved. A drift ticket (PR #3254) once claimed a `/rentals`→`/bookings/*`
  route rewire; that is a false positive — PR #3254 only wired the pages to the
  real `/api/v1/rentals` **API**, where `/api/v1/rentals/bookings` is the backend
  sub-path. Do not rename the route ids in this screen-map to a top-level
  `/bookings/*`; no such ppt-web route exists.
- 2026-11-04 — **connections actions, booking create/edit, full rentals i18n.**
  `/rentals/connections`: Disconnect asks in the app `ConfirmationDialog`, then
  `PUT /rentals/connections/{id}` `{is_active:false}` (connection + settings
  kept); a disconnected card offers Reconnect (`is_active:true`); a pending
  (never synced) card's "Connect" goes to `/settings/integrations` (OAuth /
  Booking.com mapping live there). The gear opens `ConnectionSettingsDialog`:
  `GET /rentals/connections/{id}` → listing id, listing URL, calendar sync,
  sync interval, block other platforms → `PUT`; "Remove connection" →
  confirm → `DELETE`. The server COALESCEs every field, so a text field can be
  cleared only to `""`, never back to null. `/rentals/bookings` "New booking"
  opens `BookingFormDialog` (`POST /rentals/bookings`, 409 → "unit not
  available"); the list's edit goes to `/rentals/bookings/{id}?edit=1`, where
  the same dialog edits via `PUT /rentals/bookings/{id}`. Cancel booking and
  delete guest now confirm first; add / edit guest open `GuestForm` in a dialog
  on the detail page (was a redirect to `/rentals/guests`, which never lists a
  booking without pending guests). Detail shows unit/building from the picker
  model and guest vs internal notes separately. Whole `rentals` namespace
  translated in sk/cs/de/pl/hu with real plurals (`_one/_few/_many/_other`);
  dates/currency/percent/"last sync" use the UI language. Tests:
  `routes/groups/rentals.connections.test.tsx`, `features/rentals/formMappers.test.ts`,
  `pages/BookingsPage.test.tsx`, `pages/BookingDetailPage.test.tsx`,
  `i18n/rentalsI18n.test.ts` (parity, plural forms, placeholders, used keys).
- 2026-11-05 — **calendar + daňový výkaz wired to real data.** `/rentals/calendar`
  loads `GET /rentals/calendar/{unit_id}` for the visible Monday-first month grid
  (unit picker from real buildings/units, `?unit=` in the URL, Intl month/day
  names). Events are half-open (`end_date` = check-out / first free day); blocks
  are created inclusive in the UI and sent with `block_end = last day + 1` after
  an availability check. Clicking a reservation resolves the booking via
  `GET /rentals/bookings?unit_id&from_date&to_date` (calendar events carry the
  block id, not the booking id); clicking a manual block offers removal.
  `/rentals/reports` is now the authority guest report ("Daňový výkaz"): building
  + authority + month/quarter/year → `POST /rentals/reports/preview` (guests,
  reservations, nationality breakdown), save via `POST /rentals/reports`, stored
  list via `GET /rentals/reports`, "mark as submitted" via
  `POST /rentals/reports/{id}/submit`. Income/expense/income-tax figures and file
  export are hidden — the server computes neither and never sets
  `report_file_url` (a Download link appears only if it does). Calendar + tax keys
  translated in all six locales; the rest of the `rentals` namespace is still
  en-only. Tests: `features/rentals/mappers.test.ts`,
  `pages/CalendarPage.test.tsx`, `pages/TaxReportPage.test.tsx`,
  `routes/groups/rentals.properties.test.ts`, `i18n/rentalsCalendarTaxI18n.test.ts`.
- 2026-08-04 — **rentals mutations now guard auth (session-expiry UX), PR #2648.**
  The rentals route group (`groups/rentals.tsx`) no longer dereferences `auth!`
  on the request path. All 10 rentals request sites route through
  `requireRentalsAuthHeaders(auth)`, which throws a typed
  `AuthError('SESSION_EXPIRED')` when the session is lost mid-flight instead of
  raising an opaque `TypeError`. The four mutations —
  `rentalsApiCreateConnection` (create connection), `rentalsApiSyncPlatforms`
  (sync), `rentalsApiCheckIn`, `rentalsApiCheckOut` — wire
  `handleRentalsAuthError(error, logout)` as their TanStack Query `onError`: a
  session-loss `AuthError` calls AuthContext `logout()`, which clears the
  session and lets `ProtectedRoute` redirect to `/login` (the app's existing
  dropped-session UX); non-session errors are left untouched. Queries were
  already gated on `enabled: !!auth` and were converted to the same helper for
  consistency. Regression coverage:
  `frontend/apps/ppt-web/src/routes/groups/rentals.auth-guard.test.tsx`
  (`requireRentalsAuthHeaders(null)` throws `AuthError`, not `TypeError`; a
  wired `useMutation` settles in a handled `AuthError` state and never hits the
  API). `buildStatus`/`apiStatus` unchanged — this is a robustness/UX guard, not
  a surface change.
- 2026-07-09 — created this screen-map to give UC-29 (and UC-30) a canonical
  home. UC-29 had only been attached to `ppt/settings-integrations` (the Airbnb
  connect sub-flow, gap-83-1); the primary rentals management surface at
  `/rentals` and its sibling routes had no screen-map at all.
- `endpoints` left empty: the rentals endpoints are not (yet) in the
  `@ppt/sitemap` endpoint catalogue (same situation as `ppt/settings-integrations`).
- `apiStatus: partial` — bookings, guests, connections, statistics, calendar and
  the authority guest report are live. Still missing server-side: rental
  income / expense / income-tax computation and report file rendering. iCal
  feeds (`/rentals/ical*`) have server routes but no UI yet.
- No `sitemapRefs`: the `/rentals*` routes are not present in `@ppt/sitemap`
  (only `/settings/integrations` is). The rest of the rentals routes remain
  unmapped in the sitemap + screen-map tree — a follow-up drift item.

## Agent Log
- 2026-12-12 — agent: screen-map-drift-pr-3999-ppt — reconciled this anchor with
  PR #3999 (merged to `dev`), which added a load-error state to the
  `/rentals/connections` (`PlatformConnectionsPage`) and `/rentals/guests`
  (`GuestRegistrationPage`) list queries: both route wrappers in
  `groups/rentals.tsx` now wire `isError` + `onRetry={() => refetch()}` and the
  pages render a `role="alert"` + Retry (matching the dashboard/bookings error
  pattern); new `rentals.connections.loadFailed` + `rentals.guests.loadFailed`
  i18n keys in all six locales. Docs-only screen-map reconcile under Notes >
  Specific; no route, component, or frontmatter outcome changed
  (`buildStatus: shipped`, `apiStatus: partial` unchanged). `/screens validate`
  clean.
- 2026-11-24 — agent: ppt-web: booking cards only show Edit/Cancel when the page handles them.
- 2026-11-05 — agent: screen-map-drift-pr-3254-ppt — investigated the drift
  ticket claiming PR #3254 "rewired ppt-web rentals routes to `/bookings/*`".
  **Confirmed the rewire did not happen.** PR #3254
  ("fix(ppt-web): wire rentals pages to the real rentals API", merged to `dev`)
  wired the rentals pages + hand-written api-client to the real
  `/api/v1/rentals` routes (`backend/servers/api-server/src/routes/rentals.rs`,
  `frontend/packages/api-client/src/rentals/`); that work is already captured in
  the 2026-11-04 / 2026-11-05 Notes entries. The React Router UI routes are
  unchanged — still `/rentals`, `/rentals/connections`, `/rentals/bookings`,
  `/rentals/bookings/:bookingId`, `/rentals/calendar`, `/rentals/guests`,
  `/rentals/reports` (verified against the `<Route path=…>` table in
  `frontend/apps/ppt-web/src/routes/groups/rentals.tsx`). The `/bookings` strings
  in the diff are the `/api/v1/rentals/bookings` API sub-path, not a UI-route
  rewire — a false-positive drift signal. No route-id, related-screen, or
  frontmatter changes were warranted; the screen-map already matches the code.
  `/screens validate` clean (170 maps, 0 errors, 0 warnings).
- 2026-11-04 — agent: wired connection disconnect/reconnect/settings/remove
  (`GET|PUT|DELETE /rentals/connections/{id}`) with confirm dialogs, booking
  create/edit dialogs (`POST|PUT /rentals/bookings`), guest add/edit dialogs and
  cancel/delete confirmations on the detail page; translated the full `rentals`
  namespace into sk/cs/de/pl/hu; localized dates, currency and relative sync
  times. `apiStatus` stays `partial` (income/tax + iCal UI).
- 2026-11-05 — agent: wired `/rentals/calendar` (calendar events, blocks,
  availability, booking lookup) and `/rentals/reports` (daňový výkaz preview /
  save / submit / list) to the real rentals API; real building/unit pickers on
  calendar, bookings, connections and reports; Calls list updated to the
  hand-written rentals client. `apiStatus` stays `partial` (see Notes).
- 2026-08-18 — agent: screen-map-drift-pr-2647-ppt-retry2 — noted i18n update in
  PR #2647: `BookingDetailPageRoute` in `frontend/apps/ppt-web/src/routes/groups/rentals.tsx`
  now renders its missing-param fallback via
  `t('errors.bookingNotFound', 'Booking not found')` (was hardcoded English);
  `errors.bookingNotFound` key added to all locale bundles;
  `useTranslation()` hook added inside the route wrapper. The dedicated
  `/rentals/bookings/:bookingId` (BookingDetailPage) route still has no
  standalone screen-map — logged here on the rentals-dashboard anchor as an
  interim home per the parent screen-map convention (existing follow-up drift
  for the whole `/rentals/*` sub-tree already noted below). No route or
  component change.
- 2026-08-04 — agent: screen-map-drift-pr-2648-ppt — reconciled this screen-map
  with PR #2648 (guard rentals mutation auth). Documented the mutation
  auth-guard / session-expiry redirect behavior (`requireRentalsAuthHeaders` +
  `handleRentalsAuthError` on all four rentals mutations) under Notes > Specific.
  Docs-only screen-map reconcile; no frontmatter outcome changed.
- 2026-07-09 — agent: gap-screens-link-uc-29 — created the Short-Term Rentals
  Dashboard screen-map and linked UC-29 (+ UC-30) to it, giving the
  Short-Term Rental Management use case a canonical screen-map home beyond the
  Airbnb-connect sub-flow already tracked on ppt/settings-integrations.

---
id: ppt/financial-payments
name: Payment Management
product: ppt
sitemapRefs: {}
implementations:
  ppt-web:
    route: "/financial/payments"
    component: PaymentManagementPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: partial
endpoints: []
relatedScreens:
  - id: ppt/financial
    rel: parent
sharedComponents: []
diagrams: []
useCases: []
epics:
  - Epic-11
designSources: []
owner: pm-frontend
---

# Payment Management

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

## Notes

### Specific (recent)
- 2026-12-03 — **API base-URL unified (PR #4008).** The manager-gated `/financial/payments/new`
  record form lives in `routes/groups/financial-detail.tsx`; its unit picker is fed by the shared
  `useOrgUnitOptions` helper, which builds a per-building units client with
  `createBuildingsApi({ baseUrl: API_BASE_URL })`. That `baseUrl` previously read the undeclared
  `import.meta.env.VITE_API_BASE_URL ?? ''`; it now reads the single source of truth `API_BASE_URL`
  (from `src/lib/apiBaseUrl.ts`, resolving `VITE_API_URL`). Behaviour is identical when both env
  vars agree; the fix removes the silent fall-back to the SPA origin when only the documented
  `VITE_API_URL` was set. No route/component/buildStatus/apiStatus change — docs-only reconcile.
- 2026-11-18 — **auth guard (PR #3606)**: `/financial/payments` is now wrapped in `<ProtectedRoute>` (auth-only, not role-gated) in `routes/groups/financial.tsx` — previously a bare `<Route>` that rendered the page chrome for an anonymous visitor. Payments is `managerOnly: false` (residents view their own payments), so it stays auth-only; an anonymous visitor is now redirected to `/login` (return URL captured). The manager-gated `/financial/payments/new` record form is unchanged. `buildStatus`/`apiStatus` unchanged. Guard regression-covered by `routes/groups/core-route-groups-auth-guard.route.test.tsx`.
- 2026-11-04 — **`/financial/payments/new` now registered** (`PaymentForm` →
  `recordPayment`, optional `?unitId=` preselect) in `routes/groups/financial-detail.tsx`,
  manager-gated. The Recent Payments "view all" link, which navigated to the first
  payment's `/financial/payments/:id` (no payment-detail screen exists), is hidden:
  `onNavigateToDetail` is now optional and the route omits it. PaymentForm copy
  i18n'd (`financial.paymentForm.*`, `financial.paymentMethods.*`).
- 2026-08-04 — **money-movement mutations now surface failures via error toast, PR #2649.**
  The two reconciliation mutations in `PaymentManagementPageRoute`
  (`groups/financial.tsx`) — `matchMutation` (`allocatePayment`, the "Match"
  action) and `autoMatchMutation` (`autoMatchPayments`, "Auto-Match All") —
  previously had `onSuccess` (invalidate payments/invoices) but **no `onError`**,
  so a rejected reconciliation call produced zero user feedback (the click looked
  like a no-op). Both mutations now wire `onError` handlers that fire an `error`
  `useToast()` — titles `financial.payments.matchFailed` ("Failed to allocate
  payment") / `financial.payments.autoMatchFailed` ("Failed to auto-match
  payments") via the established `t(key, { defaultValue })` fallback (same UX as
  the sibling `sendInvoice`/`downloadInvoicePdf` toasts in
  `InvoiceManagementPageRoute`). Handlers only raise a toast — no query/form
  state is touched, so pending reconciliation input is preserved. Regression
  coverage: `frontend/apps/ppt-web/src/routes/groups/financial.payments-onerror.route.test.tsx`
  (mounts the production `/financial/payments` route, drives "Auto-Match All"
  against a rejecting `autoMatchPayments`, asserts the error toast). This is a
  failure-feedback UX addition — `buildStatus`/`apiStatus` unchanged.
- 2026-05-18 — audit: stub created from `frontend/apps/ppt-web/src/App.tsx:530`.

## Agent Log

- 2026-12-03 — agent: test-gap-pr-4008-screen-map-drift-ppt — reconciled with merged PR #4008 (`code-review-ppt-web-core-api-base-url-env-split: unify ppt-web core API base URL onto a single VITE_API_URL`). `routes/groups/financial-detail.tsx` (which hosts `/financial/payments/new`, attached to this screen-map) now sources the units-picker client base URL from the new `API_BASE_URL` helper (`src/lib/apiBaseUrl.ts` → `VITE_API_URL`) instead of the divergent/undeclared `VITE_API_BASE_URL`. No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-18 — agent: screen-map-drift-pr-3606-ppt — reconciled with merged PR #3606: the previously-bare `/financial/payments` route is now wrapped in `<ProtectedRoute>` (auth-only, `managerOnly: false`) in `routes/groups/financial.tsx`; anonymous visitors redirect to `/login` (return URL captured). No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-05 — agent: screen-map-drift-pr-3242-ppt — reconcile i18n drift from PR #3242 (`fix(ppt-web): localize financial, buildings and my-unit pages`, merged 2026-11-04). `PaymentManagementPage` + `PaymentForm`/`RecentPaymentsList`/`ReconciliationTable` moved hardcoded English into `financial.*` i18n keys across en/sk/cs/de/pl/hu; payment-status/method enums map to keys with a raw-value fallback; the raw `common.startDate`/`common.endDate` filter labels were replaced with real keys; money/dates format via `i18n.language`. No frontmatter change — docs-only.
- 2026-11-04 — agent: r3-nav-roles — "Record payment" only for managers (`onNavigateToRecord` omitted for residents) (audit r3 #14).
- 2026-08-04 — agent: screen-map-drift-pr-2649-ppt — reconciled this screen-map
  with PR #2649 (surface rentals/financial mutation failures via error toast).
  Documented the new `onError` error-toast wiring on the `allocatePayment` /
  `autoMatchPayments` money-movement mutations under Notes > Specific. Note: the
  merged #2649 diff only touched `groups/financial.tsx` (+ its route test) — the
  rentals `onError` handling referenced in the PR body is the #2648 auth-guard,
  already tracked on `ppt/rentals-dashboard`, so no rentals screen-map change was
  warranted. Docs-only reconcile; no frontmatter outcome changed.
- 2026-05-18 — agent: created stub for unmapped route.
- 2026-06-22 — agent: confirmed PaymentManagementPageRoute wired (#975.5) to listPayments + listUnallocatedPayments + listInvoices via TanStack Query, with allocatePayment (onMatch) and autoMatchPayments (onAutoMatch) mutations; apiStatus stub -> partial (no building_id filter param; buildings stays []).
- 2026-11-04 — agent: registered `/financial/payments/new` (attached here), hid the dead payment-detail "view all" link, i18n'd PaymentForm.

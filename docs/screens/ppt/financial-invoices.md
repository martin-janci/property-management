---
id: ppt/financial-invoices
name: Invoice Management
product: ppt
sitemapRefs: {}
implementations:
  ppt-web:
    route: "/financial/invoices"
    component: InvoiceManagementPage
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

# Invoice Management

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

## Notes

### Specific (recent)
- 2026-12-03 — **API base-URL unified (PR #4008).** The create/detail routes live in
  `routes/groups/financial-detail.tsx`; its `useOrgUnitOptions` unit-picker helper (feeding
  the `/financial/invoices/new` `InvoiceForm` and the `InvoiceDetail` "Record payment" flow)
  builds its per-building units client with `createBuildingsApi({ baseUrl: API_BASE_URL })`.
  That `baseUrl` previously read the undeclared `import.meta.env.VITE_API_BASE_URL ?? ''`;
  it now reads the single source of truth `API_BASE_URL` (from `src/lib/apiBaseUrl.ts`,
  resolving `VITE_API_URL`). Behaviour is identical when both env vars agree; the fix removes
  the silent fall-back to the SPA origin when only the documented `VITE_API_URL` was set. No
  route/component/buildStatus/apiStatus change — docs-only reconcile.
- 2026-12-01 — **manager role-gate regression-locked (PR #3966).** `/financial/invoices`
  (`InvoiceManagementPageRoute`) is wrapped `<ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>`
  in `routes/groups/financial.tsx`; a signed-in resident gets Access-Denied (list query never
  fires, and it is *not* a `/login` bounce), an anonymous visitor redirects to `/login`, and a
  manager reaches the page. This gate was already correct in production — what was missing was
  coverage, now added by `routes/groups/financial.list-role-gate.route.test.tsx` (lock-in /
  characterization test; drop `requiredRoles` from this route and the resident-denied case
  fails). Sibling create/detail routes keep their own gate (`financial-detail.route.test.tsx`).
  No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-04 — **create + detail sub-routes now registered.** `/financial/invoices/new`
  (`InvoiceForm` → `createInvoice`, unit picker fed by `useBuildings` + per-building
  `/buildings/{id}/units`) and `/financial/invoices/:invoiceId` (`InvoiceDetail` →
  `getInvoice`, with `sendInvoice` / `downloadInvoicePdf` / "Record payment" →
  `/financial/payments/new?unitId=`) live in `routes/groups/financial-detail.tsx`,
  registered from `AppRoutes`, manager-gated (`MANAGER_ROLES`). Previously the
  "New invoice" button and invoice-row clicks fell through to not-found. Form /
  detail copy is now i18n'd (`financial.invoiceForm.*`, `financial.invoiceDetail.*`).
  Test: `routes/groups/financial-detail.route.test.tsx`.
- 2026-05-18 — audit: stub created from `frontend/apps/ppt-web/src/App.tsx:526`.

## Agent Log
- 2026-12-03 — agent: test-gap-pr-4008-screen-map-drift-ppt — reconciled with merged PR #4008 (`code-review-ppt-web-core-api-base-url-env-split: unify ppt-web core API base URL onto a single VITE_API_URL`). `routes/groups/financial-detail.tsx` (which hosts `/financial/invoices/new` + `/financial/invoices/:invoiceId`, both attached to this screen-map) now sources the units-picker client base URL from the new `API_BASE_URL` helper (`src/lib/apiBaseUrl.ts` → `VITE_API_URL`) instead of the divergent/undeclared `VITE_API_BASE_URL`. No route/component/buildStatus/apiStatus change — docs-only.
- 2026-12-01 — agent: test-gap-pr-3966-screen-map-drift-ppt — reconciled with merged PR #3966 (`code-review-ppt-web-core-financial-routes-unguarded: lock in manager-role gate on financial list routes`). The `/financial/invoices` list route's existing `requiredRoles={MANAGER_ROLES}` gate is now regression-covered by `routes/groups/financial.list-role-gate.route.test.tsx` (resident-denied / anonymous→/login / manager-allowed). No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-05 — agent: screen-map-drift-pr-3242-ppt — reconcile i18n drift from PR #3242 (`fix(ppt-web): localize financial, buildings and my-unit pages`, merged 2026-11-04). The list/detail surfaces (`InvoiceList`/`InvoiceDetail`/`InvoiceForm`/`InvoiceStatusChart`/`OverdueInvoicesList`) moved their remaining hardcoded English into `financial.*` i18n keys across en/sk/cs/de/pl/hu; invoice-status enum maps to keys with a raw-value fallback; money/dates format via `i18n.language`. No frontmatter change — docs-only.
- 2026-05-18 — agent: created stub for unmapped route.
- 2026-06-03 — agent: confirmed InvoiceManagementPageRoute wired to listInvoices (status + pagination) + sendInvoice via TanStack Query (#975.2); apiStatus -> partial (no building_id/search params).
- 2026-11-04 — agent: registered `/financial/invoices/new` + `/financial/invoices/:invoiceId` (attached to this screen-map; no separate maps) and i18n'd InvoiceForm/InvoiceDetail.

## Agent Log

<!-- newest entries on top -->

- 2026-11-04 — agent: registered /financial/invoices/:invoiceId — deep-links the InvoiceDetail modal (getInvoice) over the list; /financial/invoices/new still has no create page

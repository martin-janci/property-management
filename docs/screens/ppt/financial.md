---
id: ppt/financial
name: Financial Dashboard
product: ppt
sitemapRefs: {}
implementations:
  ppt-web:
    route: "/financial"
    component: FinancialDashboardPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: partial
endpoints: []
relatedScreens:
  - id: ppt/financial-reports
    rel: child
sharedComponents: []
diagrams: []
useCases: []
epics:
  - Epic-11
designSources: []
owner: pm-frontend
---

# Financial Dashboard

Stubbed by team audit on 2026-05-18. Route exists in code; flesh out useCases, epics, and redesign notes when known.

## Notes

### Specific (recent)
- 2026-05-18 — audit: stub created from `frontend/apps/ppt-web/src/App.tsx:522`.
- 2026-08-31 — realtime sync (PR #2889): the `financial` query root now auto-refetches on a `notification.created` frame with `category: financial`. Previously `WebSocketContext.eventToQueryKeys` keyed on dead `entity:*` names the api-server never emits (100% dead sync); PR #2889 added `categoryToQueryKeys.financial → ['financial']` and wired `App.tsx`'s `onEntityEvent`. REST wiring unchanged (apiStatus stays partial — no org-wide payments endpoint).
- 2026-11-05 — i18n (PR #3242): the dashboard, its filters and all financial sub-views (invoices, payments, budgets, reports) are fully localized via `financial.*` keys (sk/cs/de/pl/hu, plurals one/few/many/other for sk/cs/pl); money/dates respect `i18n.language` with EUR kept; enum statuses render via keys with a raw-value fallback.
- 2026-11-18 — **auth guard (PR #3606)**: the `/financial` dashboard is now wrapped in `<ProtectedRoute>` (auth-only, not role-gated) in `routes/groups/financial.tsx` — previously a bare `<Route>` that rendered the page chrome for an anonymous visitor. The dashboard is resident-reachable (the nav entry carries no `audience: 'manager'`), so it stays auth-only; the sensitive `/financial/invoices`, `/financial/budgets`, `/financial/reports` sub-routes keep their existing `requiredRoles={MANAGER_ROLES}` gate. An anonymous visitor is now redirected to `/login` (return URL captured). `buildStatus`/`apiStatus` unchanged. Guard regression-covered by `routes/groups/core-route-groups-auth-guard.route.test.tsx`. (Whether the dashboard should additionally be manager-gated is a separate open role-gating question, out of scope for this auth-guard fix.)
- 2026-12-01 — **list-route manager gate regression-locked (PR #3966)**: the three manager-gated financial *list* sub-routes — `/financial/invoices`, `/financial/reports`, `/financial/budgets` — now have explicit lock-in coverage for their `requiredRoles={MANAGER_ROLES}` gate in `routes/groups/financial.list-role-gate.route.test.tsx` (per route: resident denied / anonymous → `/login` / manager allowed). No production guard was missing (the gate pre-existed; this is characterization coverage). The auth-only `/financial` + `/financial/payments` entries remain covered by `core-route-groups-auth-guard.route.test.tsx`. Docs-only.

## Agent Log

- 2026-12-01 — agent: test-gap-pr-3966-screen-map-drift-ppt — reconciled with merged PR #3966 (`code-review-ppt-web-core-financial-routes-unguarded: lock in manager-role gate on financial list routes`). The manager role-gate on the `/financial/invoices`, `/financial/reports` and `/financial/budgets` list sub-routes is now regression-locked by `routes/groups/financial.list-role-gate.route.test.tsx`; the finding's auth-guard half was already closed by #3606. No route/component/buildStatus/apiStatus change — docs-only. Child screen maps (`financial-invoices`, `financial-reports`, `financial-budgets`) updated in the same change.
- 2026-11-18 — agent: screen-map-drift-pr-3606-ppt — reconciled with merged PR #3606: the previously-bare `/financial` dashboard route is now wrapped in `<ProtectedRoute>` (auth-only) in `routes/groups/financial.tsx`; anonymous visitors redirect to `/login` (return URL captured). Sensitive invoices/budgets/reports sub-routes keep their manager role-gate. No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-05 — agent: screen-map-drift-pr-3242-ppt — reconcile i18n drift from PR #3242 (`fix(ppt-web): localize financial, buildings and my-unit pages`, merged 2026-11-04). `FinancialDashboardPage` and its financial components moved hardcoded English into `financial.*` i18n keys across en/sk/cs/de/pl/hu; money and dates now format via `i18n.language` + Intl (currency stays EUR); invoice/payment/budget status + payment-method enums map to keys with a raw-value fallback; `/financial/payments` date filters use real `startDate`/`endDate` keys (were raw `common.startDate`/`common.endDate`); added aria-labels to icon-only and unlabeled filter controls. No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-04 — agent: r3-nav-roles follow-up — quick-nav shows Invoices, Budgets and Reports only to `isManagerRole` users; residents see Payments only (audit r3 #14).
- 2026-08-31 — agent: screen-map-drift-pr-2889-ppt — reconcile drift from PR #2889 (realtime ws→query-invalidation fix). ppt-web `WebSocketContext` re-keyed cache invalidation to canonical `domain.action` events and its `notification.created` subscriber routes by `payload.category`, so `category=financial` now invalidates the `financial` root; `App.tsx` wires `onEntityEvent`. No route/component/endpoint/status change — frontmatter unchanged; docs-only.
- 2026-05-18 — agent: created stub for unmapped route.
- 2026-06-03 — agent: confirmed FinancialDashboardPageRoute wired to getARAgingReport/getOverdueInvoices/listInvoices via TanStack Query (#975.1); apiStatus -> partial (no org-wide payments endpoint).

## Agent Log

<!-- newest entries on top -->

- 2026-11-04 — agent: added quick-nav cards to invoices/payments/budgets/reports; recent payments wired to listPayments(limit 5); overdue View → /financial/invoices/:id; building/date filters hidden (no API filter params)

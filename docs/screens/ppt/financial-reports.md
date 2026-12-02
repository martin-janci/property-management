---
id: ppt/financial-reports
name: Financial Reports
product: ppt
sitemapRefs: {}
implementations:
  ppt-web:
    route: "/financial/reports"
    component: FinancialReportsPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: complete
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

# Financial Reports

Tabbed financial statement viewer: Income Statement, Balance Sheet, and Cash Flow.
Income statement and cash flow use a from/to date range (default year-to-date);
the balance sheet uses an as-of date (default today). Each report renders as a
card/table and offers PDF + Excel (xlsx) export, which streams the backend blob
to a browser download.

## Notes

### Specific (recent)
- 2026-12-01 — **manager role-gate regression-locked (PR #3966).** `/financial/reports`
  (`FinancialReportsPageRoute`) is wrapped `<ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>`
  in `routes/groups/financial.tsx`; a signed-in resident gets Access-Denied (the income-statement
  query never fires, and it is *not* a `/login` bounce), an anonymous visitor redirects to
  `/login`, and a manager reaches the page. The gate was already correct — coverage was the gap,
  now filled by `routes/groups/financial.list-role-gate.route.test.tsx` (lock-in /
  characterization test). No route/component/buildStatus/apiStatus change — docs-only.
- 2026-06-22 — BIT-222: page + IncomeStatementView / BalanceSheetView / CashFlowView
  components created; route `/financial/reports` wired in `routes/groups/financial.tsx`
  via TanStack Query (one query per active tab) against the Story 11.7 endpoints.

## Agent Log
- 2026-12-01 — agent: test-gap-pr-3966-screen-map-drift-ppt — reconciled with merged PR #3966 (`code-review-ppt-web-core-financial-routes-unguarded: lock in manager-role gate on financial list routes`). The `/financial/reports` list route's existing `requiredRoles={MANAGER_ROLES}` gate is now regression-covered by `routes/groups/financial.list-role-gate.route.test.tsx` (resident-denied / anonymous→/login / manager-allowed). No route/component/buildStatus/apiStatus change — docs-only.
- 2026-11-05 — agent: screen-map-drift-pr-3242-ppt — reconcile i18n drift from PR #3242 (`fix(ppt-web): localize financial, buildings and my-unit pages`, merged 2026-11-04). `FinancialReportsPage` + `ARAgingTable`/`BalanceSheetView`/`CashFlowView`/`IncomeStatementView`/`BuildingFilter`/`DateRangeFilter` moved hardcoded English into `financial.*` i18n keys across en/sk/cs/de/pl/hu; money/dates format via `i18n.language` + Intl (currency stays EUR). No frontmatter change — docs-only.
- 2026-07-13 — agent: gap-screens-normalize-frontmatter — normalized story-id-style epic ref(s) Epic-11-7 → Epic-11 (strip story suffix); /screens validate clean.
- 2026-06-22 — FrontendEngineer: created screen + screen-map for Story 11.7 FE
  follow-up (BIT-222). Backend endpoints live on dev (PRs #1717 + #1723).

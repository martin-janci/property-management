/// <reference types="vitest/globals" />
/**
 * Financial dashboard loading-state regression (code-review finding
 * code-review-ppt-web-core-financial-dash-false-zeros).
 *
 * The sibling fetch-error fix (financial.dashboard-error.route.test.tsx) added a
 * dedicated error state, but the *loading* window had the same false-data flaw:
 * while the AR-aging / overdue / invoices / payments queries were still in
 * flight, `metrics` collapsed to zeros (`totals` all-zero, empty reduce sums)
 * so the three headline `MetricCard`s rendered `formatCurrency(0)` (e.g.
 * "€0.00") and `InvoiceStatusChart` (total 0) rendered its "No invoices yet"
 * empty state. A manager could not tell a still-loading dashboard from one whose
 * organization genuinely has €0 outstanding and no invoices — fabricated zeros
 * presented as real figures.
 *
 * The fix threads `isLoading` into the metric cards and the invoice-status chart
 * so each renders a skeleton (role="status") instead of a zero/empty figure
 * while data is loading. These tests pin that contract:
 *
 *  - while the queries are pending, the headline metrics and the invoice chart
 *    render loading skeletons, NOT a zeroed-out dashboard (fails on `main`,
 *    where the zeros/empty state leak through);
 *  - the chart's "empty" state is NOT shown during loading;
 *  - the error state is NOT shown during loading (loading != error).
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import { type ReactNode, Suspense } from 'react';
import { MemoryRouter, Routes } from 'react-router-dom';
import { financialRoutes } from './financial';

vi.mock('react-i18next', async (importOriginal) => ({
  ...(await importOriginal<typeof import('react-i18next')>()),
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      typeof opts?.defaultValue === 'string' ? opts.defaultValue : key,
    i18n: { language: 'en' },
  }),
}));

vi.mock('../../components', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../components')>()),
  useToast: () => ({ showToast: vi.fn() }),
  ProtectedRoute: ({ children }: { children: ReactNode }) => children,
}));

vi.mock('../../contexts', () => ({
  useAuth: () => ({ user: { id: 'user-1', organizationId: 'org-1', role: 'manager' } }),
}));

const mockGetARAgingReport = vi.fn();
const mockGetOverdueInvoices = vi.fn();
const mockListInvoices = vi.fn();
const mockListPayments = vi.fn();

vi.mock('@ppt/api-client', () => ({
  getARAgingReport: (...args: unknown[]) => mockGetARAgingReport(...args),
  getOverdueInvoices: (...args: unknown[]) => mockGetOverdueInvoices(...args),
  listInvoices: (...args: unknown[]) => mockListInvoices(...args),
  listPayments: (...args: unknown[]) => mockListPayments(...args),
  getInvoice: vi.fn(),
  listUnallocatedPayments: vi.fn().mockResolvedValue([]),
  allocatePayment: vi.fn(),
  autoMatchPayments: vi.fn(),
  getBalanceSheet: vi.fn(),
  getCashFlowReport: vi.fn(),
  getIncomeStatement: vi.fn(),
  downloadInvoicePdf: vi.fn(),
  exportReport: vi.fn(),
  sendInvoice: vi.fn(),
  getBudgetSummary: vi.fn(),
  listBudgets: vi.fn(),
  budgetKeys: { list: () => ['budgets'], summary: (id: string) => ['budget', id] },
  useBuildings: () => ({ data: { items: [] } }),
}));

function renderAt(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Suspense fallback={<div>loading…</div>}>
          <Routes>{financialRoutes()}</Routes>
        </Suspense>
      </MemoryRouter>
    </QueryClientProvider>
  );
}

beforeEach(() => {
  mockGetARAgingReport.mockReset();
  mockGetOverdueInvoices.mockReset();
  mockListInvoices.mockReset();
  mockListPayments.mockReset();
});

/** Keep every dashboard query pending so the route stays in its loading state. */
function mockAllPending() {
  const never = () => new Promise(() => {});
  mockGetARAgingReport.mockImplementation(never);
  mockGetOverdueInvoices.mockImplementation(never);
  mockListInvoices.mockImplementation(never);
  mockListPayments.mockImplementation(never);
}

describe('FinancialDashboardPageRoute loading state', () => {
  it('renders metric + chart skeletons instead of zeroed figures while loading', async () => {
    mockAllPending();
    renderAt('/financial');

    // Quick-nav renders immediately; the skeletons prove we're in the loading
    // (not error, not empty) state.
    await screen.findByRole('navigation', { name: 'financial.dashboard.quickNav.label' });

    // Three headline MetricCards show a labelled loading skeleton...
    const metricSkeletons = await screen.findAllByLabelText('financial.dashboard.loading');
    expect(metricSkeletons).toHaveLength(3);

    // ...and the invoice-status chart shows its own skeleton.
    expect(screen.getByLabelText('financial.invoiceChart.loading')).toBeInTheDocument();
  });

  it('does NOT show the chart empty state or the error state while loading', async () => {
    mockAllPending();
    renderAt('/financial');

    await screen.findByLabelText('financial.invoiceChart.loading');

    // The zero-total "No invoices yet" empty state must not masquerade as a
    // real result while data is still loading.
    expect(screen.queryByText('financial.invoiceChart.empty')).not.toBeInTheDocument();
    // Loading is not a failure.
    expect(screen.queryByText('financial.dashboard.loadFailed')).not.toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

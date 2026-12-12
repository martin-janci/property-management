/// <reference types="vitest/globals" />
/**
 * Invoice + payment lists: the building dropdown used to hold only "All
 * buildings" (the routes passed `buildings={[]}`) and a picked building was
 * never sent to the server. The api-server now filters both lists by
 * `building_id`; these tests pin the route wiring.
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { type ReactNode, Suspense } from 'react';
import { MemoryRouter, Routes } from 'react-router-dom';
import { financialRoutes } from './financial';

// ── i18n: resolve keys to their defaultValue (or the bare key) ──
vi.mock('react-i18next', async (importOriginal) => ({
  ...(await importOriginal<typeof import('react-i18next')>()),
  useTranslation: () => ({
    t: (key: string, opts?: { defaultValue?: string }) => opts?.defaultValue ?? key,
  }),
}));

// ── toast: capture, keep every other component export real. ProtectedRoute is
//    neutralised to a pass-through so this test exercises the page's query-load
//    error surfacing, not the route's auth gate (covered by
//    core-route-groups-auth-guard.route.test.tsx); mirrors the sibling
//    financial.dashboard-error test. ──
const mockShowToast = vi.fn();
vi.mock('../../components', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../components')>()),
  useToast: () => ({ showToast: mockShowToast }),
  ProtectedRoute: ({ children }: { children: ReactNode }) => children,
}));

// ── auth: manager user with an org so the queries enable ──
vi.mock('../../contexts', () => ({
  useAuth: () => ({ user: { id: 'user-1', organizationId: 'org-1', role: 'manager' } }),
}));

const mockListPayments = vi.fn();
const mockListInvoices = vi.fn();
const mockGetARAgingReport = vi.fn();
const mockGetOverdueInvoices = vi.fn();

vi.mock('@ppt/api-client', () => ({
  // The invoice / payment routes feed their building filter from GET /buildings.
  useBuildings: () => ({ data: { items: [{ id: 'b-1', name: 'Hlavná 1' }] } }),
  listPayments: (...args: unknown[]) => mockListPayments(...args),
  listUnallocatedPayments: vi.fn().mockResolvedValue([]),
  listInvoices: (...args: unknown[]) => mockListInvoices(...args),
  allocatePayment: vi.fn(),
  autoMatchPayments: vi.fn(),
  getARAgingReport: (...args: unknown[]) => mockGetARAgingReport(...args),
  getBalanceSheet: vi.fn(),
  getCashFlowReport: vi.fn(),
  getIncomeStatement: vi.fn(),
  getOverdueInvoices: (...args: unknown[]) => mockGetOverdueInvoices(...args),
  downloadInvoicePdf: vi.fn(),
  exportReport: vi.fn(),
  getInvoice: vi.fn(),
  sendInvoice: vi.fn(),
}));

function renderAt(path: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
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

describe('financial building filter (gap audit 2.7)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockListPayments.mockResolvedValue({ payments: [], total: 0 });
    mockListInvoices.mockResolvedValue({ invoices: [], total: 0 });
    mockGetARAgingReport.mockResolvedValue({
      as_of_date: '2026-01-01',
      entries: [],
      totals: { current: 0, days_30: 0, days_60: 0, days_90_plus: 0, total: 0 },
    });
    mockGetOverdueInvoices.mockResolvedValue([]);
  });

  it('dashboard: shows the building filter and scopes every panel to it', async () => {
    renderAt('/financial');
    const option = await screen.findByRole('option', { name: 'Hlavná 1' }, { timeout: 5000 });
    fireEvent.change(option.closest('select') as HTMLSelectElement, { target: { value: 'b-1' } });

    await waitFor(() => {
      expect(mockGetARAgingReport).toHaveBeenCalledWith(
        expect.objectContaining({ organization_id: 'org-1', building_id: 'b-1' })
      );
      expect(mockGetOverdueInvoices).toHaveBeenCalledWith('org-1', 'b-1');
      expect(mockListInvoices).toHaveBeenCalledWith(
        expect.objectContaining({ organization_id: 'org-1', building_id: 'b-1' })
      );
      expect(mockListPayments).toHaveBeenCalledWith(
        expect.objectContaining({ organization_id: 'org-1', building_id: 'b-1' })
      );
    });
  });

  it('invoices: lists the org buildings and sends the picked building_id', async () => {
    renderAt('/financial/invoices');
    const option = await screen.findByRole('option', { name: 'Hlavná 1' }, { timeout: 5000 });
    fireEvent.change(option.closest('select') as HTMLSelectElement, { target: { value: 'b-1' } });

    await waitFor(() =>
      expect(mockListInvoices).toHaveBeenCalledWith(
        expect.objectContaining({ organization_id: 'org-1', building_id: 'b-1' })
      )
    );
  });

  it('payments: sends the picked building_id', async () => {
    renderAt('/financial/payments');
    const option = await screen.findByRole('option', { name: 'Hlavná 1' }, { timeout: 5000 });
    fireEvent.change(option.closest('select') as HTMLSelectElement, { target: { value: 'b-1' } });

    await waitFor(() =>
      expect(mockListPayments).toHaveBeenCalledWith(
        expect.objectContaining({ organization_id: 'org-1', building_id: 'b-1' })
      )
    );
  });
});

/**
 * Leases route group — dashboard error-state regression test.
 *
 * Regression for the code-review finding "ppt-web leases dashboard ignores
 * query errors": `LeasesDashboardPageRoute` read only `statsQuery.data` /
 * `expiringQuery.data` and fell back to all-zero statistics and empty
 * expiration buckets, so a failed `useLeaseStatistics` / `useExpiringLeases`
 * query rendered a plausible-looking "everything is zero" dashboard with no
 * error surfaced and no retry. This pins the sibling error pattern
 * (role="alert" + retry → refetch of both queries), matching the leases list.
 */

/// <reference types="vitest/globals" />
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { Suspense } from 'react';
import { MemoryRouter, Routes } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// ── i18n: return the key (or defaultValue) so assertions are locale-agnostic ──
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: { defaultValue?: string }) => opts?.defaultValue ?? key,
    i18n: { language: 'en' },
  }),
}));

// ── toast + route guard ──
vi.mock('../../components', () => ({
  useToast: () => ({ showToast: vi.fn() }),
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

// ── auth role ──
vi.mock('../../contexts', () => ({
  useAuth: () => ({ user: { role: 'manager' } }),
}));

// ── organization ──
vi.mock('../../hooks/useOrganization', () => ({
  useOrganization: () => ({ organizationId: 'org-1', organizationName: 'Acme s.r.o.' }),
}));

// ── api-client: configurable stats / expiring query results + refetch spies ──
const { statsState, expiringState, statsRefetch, expiringRefetch } = vi.hoisted(() => ({
  statsState: { current: {} as Record<string, unknown> },
  expiringState: { current: {} as Record<string, unknown> },
  statsRefetch: vi.fn(),
  expiringRefetch: vi.fn(),
}));

vi.mock('@ppt/api-client', () => ({
  useLeaseStatistics: () => ({ refetch: statsRefetch, ...statsState.current }),
  useExpiringLeases: () => ({ refetch: expiringRefetch, ...expiringState.current }),
  // Imported by the module under test but unused by the dashboard route.
  useBuildings: () => ({ data: { items: [] }, isLoading: false }),
}));

import { leaseRoutes } from './leases';

function renderDashboard() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={['/leases']}>
        <Suspense fallback={<div>loading…</div>}>
          <Routes>{leaseRoutes()}</Routes>
        </Suspense>
      </MemoryRouter>
    </QueryClientProvider>
  );
}

const emptyStats = {
  total_leases: 0,
  active_leases: 0,
  expiring_soon: 0,
  pending_applications: 0,
  occupancy_rate: 0,
  total_monthly_rent: '0',
};
const emptyExpiring = {
  expiring_30_days: [],
  expiring_60_days: [],
  expiring_90_days: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  statsState.current = {};
  expiringState.current = {};
});

describe('LeasesDashboardPageRoute — query error', () => {
  it('surfaces the error state with a retry when a dashboard query fails', async () => {
    statsState.current = { data: undefined, isLoading: false, isError: true };
    expiringState.current = { data: undefined, isLoading: false, isError: false };
    renderDashboard();

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Failed to load dashboard');
    // The zero-value dashboard body must NOT render when a query errored.
    expect(screen.queryByText('leases.dashboard.title')).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await waitFor(() => {
      expect(statsRefetch).toHaveBeenCalledTimes(1);
      expect(expiringRefetch).toHaveBeenCalledTimes(1);
    });
  });

  it('renders the dashboard (not the error state) on a successful empty result', async () => {
    statsState.current = { data: emptyStats, isLoading: false, isError: false };
    expiringState.current = { data: emptyExpiring, isLoading: false, isError: false };
    renderDashboard();

    expect(await screen.findByText('leases.dashboard.title')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

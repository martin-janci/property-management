/// <reference types="vitest/globals" />
/**
 * Regression guard for the portfolio-dashboard dead-navigation finding
 * (code-review-ppt-web-ui-portfolio-dashboard-deadnav, 2026-09-05).
 *
 * The dashboard once rendered every property tile with a no-op click handler
 * whose entire body was a comment:
 *
 *   propertyCards.map((p) => <PropertyCard ... onClick={() => {
 *     // TODO: navigate to property detail route
 *   }} />)
 *
 * The tile advertised a clickable affordance (`cursor-pointer hover:shadow-lg`)
 * but did nothing when clicked — a dead-end interaction on a shipped manager
 * dashboard. PR #3408 removed the no-op onClick and made `PropertyCard`
 * non-interactive unless a real `onClick` is supplied. The property-detail
 * route this would navigate to does not exist (the portfolio-performance
 * feature is intentionally unwired — see `src/features/unwired-features.ts`),
 * so "remove the dead affordance" is the correct resolution per the finding's
 * landable remedy.
 *
 * This test renders the dashboard with a populated property grid and asserts
 * the tiles present as NON-interactive, so a future edit cannot silently
 * re-introduce a dead click target. There was no dashboard-level guard for
 * this before (the sibling dashboard tests render an empty card array).
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import type React from 'react';
import { describe, expect, it, vi } from 'vitest';
import { PortfolioDashboardPage } from './PortfolioDashboardPage';

const summary = {
  total_portfolio_value: '1000000',
  total_equity: '400000',
  total_debt: '600000',
  debt_to_equity_ratio: '1.5',
  ltv_ratio: '0.6',
  ytd_noi: '50000',
  ytd_cash_flow: '20000',
  ytd_return_pct: '0.05',
  property_count: 1,
  total_units: 10,
  occupied_units: 8,
  occupancy_rate: '0.8',
  currency: 'EUR',
  as_of_date: '2026-01-01',
};

const propertyCard = {
  property_id: 'prop-1',
  property_name: 'Riverside Apartments',
  building_address: '1 River Rd',
  current_value: '500000',
  equity: '200000',
  ltv: '0.6',
  noi: '25000',
  cap_rate: '5.0',
  cash_on_cash: '7.5',
  dscr: '1.4',
  occupancy_rate: '0.9',
  monthly_cash_flow: '1200',
  vs_benchmark_pct: '2.0',
  performance_status: 'good',
  currency: 'EUR',
};

const idleMutation = { mutate: vi.fn(), isPending: false } as const;
const idleQuery = { data: undefined, isLoading: false, isError: false } as const;

vi.mock('@ppt/api-client', () => ({
  useDashboardSummary: () => ({ data: summary, isLoading: false, isError: false }),
  usePropertyPerformanceCards: () => ({
    data: [propertyCard],
    isLoading: false,
    isError: false,
  }),
  useCashFlowTrend: () => ({ ...idleQuery, data: [] }),
  usePortfolioAlerts: () => ({ ...idleQuery, data: [] }),
  usePortfolioMetricsSummary: () => ({
    data: { property_metrics: [] },
    isLoading: false,
    isError: false,
  }),
  useMarkAlertRead: () => idleMutation,
  useResolveAlert: () => idleMutation,
  useCalculateMetrics: () => idleMutation,
}));

vi.mock('../../../components', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../components')>()),
  useToast: () => ({ showToast: vi.fn() }),
}));

function renderPage() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const Wrapper: React.FC = () => (
    <QueryClientProvider client={queryClient}>
      <PortfolioDashboardPage portfolioId="pf-1" />
    </QueryClientProvider>
  );
  return render(<Wrapper />);
}

describe('PortfolioDashboardPage property tiles — no dead navigation', () => {
  it('renders property tiles as non-interactive (no dead click affordance)', () => {
    renderPage();

    // The tile renders with its data...
    const heading = screen.getByText('Riverside Apartments');
    const tile = heading.closest('div.shadow-md');
    expect(tile).not.toBeNull();

    // ...but must NOT present as clickable: no cursor-pointer affordance and
    // not promoted to an interactive element (button / anchor). A dead onClick
    // would re-introduce `cursor-pointer` here.
    expect(tile?.className).not.toContain('cursor-pointer');
    expect(tile?.tagName).toBe('DIV');
    expect(tile?.getAttribute('role')).not.toBe('button');
  });

  it('exposes no property-tile link or button to a (non-existent) detail route', () => {
    const { container } = renderPage();

    // The portfolio-performance feature is unwired, so there is no property
    // detail route to navigate to. Guard that the property grid introduces no
    // anchor/button targeting one.
    expect(container.querySelector('a[href*="propert"]')).toBeNull();
    expect(screen.queryByRole('button', { name: /riverside apartments/i })).toBeNull();
  });
});

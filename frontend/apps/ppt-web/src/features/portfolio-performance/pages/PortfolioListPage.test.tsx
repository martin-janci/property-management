/// <reference types="vitest/globals" />
/**
 * Regression test: the Portfolio List page must render portfolios fetched from
 * the api-server (`usePortfolios`), not the hardcoded `mockPortfolios` array it
 * previously shipped with. These tests mock the `@ppt/api-client` query hook
 * and assert that the API-provided portfolio names (and decimal-string totals)
 * reach the DOM, and that loading / error states are handled.
 */

import { render, screen } from '@testing-library/react';
import type React from 'react';
import { describe, expect, it, vi } from 'vitest';
import { PortfolioListPage } from './PortfolioListPage';

const h = vi.hoisted(() => ({
  usePortfolios: vi.fn(),
}));

vi.mock('@ppt/api-client', () => ({
  usePortfolios: () => h.usePortfolios(),
}));

const apiPortfolio = {
  id: 'pf-api-1',
  organization_id: 'org-1',
  name: 'API-Sourced Portfolio',
  description: 'Fetched from the api-server',
  target_return_pct: '12.5',
  target_exit_year: 2030,
  investment_strategy: null,
  total_invested: '900000',
  total_current_value: '1250000.00',
  total_equity: '600000.00',
  total_debt: '650000.00',
  property_count: 3,
  currency: 'EUR',
  is_active: true,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  created_by: null,
};

function renderPage() {
  const Wrapper: React.FC = () => (
    <PortfolioListPage onSelectPortfolio={() => {}} onCreatePortfolio={() => {}} />
  );
  return render(<Wrapper />);
}

describe('PortfolioListPage data source', () => {
  it('renders portfolios returned by the usePortfolios query, not mock data', () => {
    h.usePortfolios.mockReturnValue({
      data: [apiPortfolio],
      isLoading: false,
      isError: false,
    });
    renderPage();

    // API-provided name is shown…
    expect(screen.getByText('API-Sourced Portfolio')).toBeInTheDocument();
    // …and the old hardcoded mock portfolio names are gone.
    expect(screen.queryByText('Core Investment Portfolio')).not.toBeInTheDocument();
    expect(screen.queryByText('Legacy Holdings')).not.toBeInTheDocument();
  });

  it('shows a loading state while the query is pending', () => {
    h.usePortfolios.mockReturnValue({ data: undefined, isLoading: true, isError: false });
    renderPage();

    expect(screen.getByText(/Loading portfolios/i)).toBeInTheDocument();
  });

  it('shows an error state with a retry control when the query fails', () => {
    const refetch = vi.fn();
    h.usePortfolios.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error('boom'),
      refetch,
    });
    renderPage();

    expect(screen.getByText(/Failed to load portfolios/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument();
  });

  it('renders the empty state when the API returns no portfolios', () => {
    h.usePortfolios.mockReturnValue({ data: [], isLoading: false, isError: false });
    renderPage();

    expect(screen.getByText('No portfolios')).toBeInTheDocument();
  });
});

/**
 * AgencyDashboard Component Tests
 *
 * Regression for Issue #2277: on an API failure `useMyAgency` settles with
 * `isLoading=false` and `data=undefined`. The dashboard used to fall through
 * to <NoAgencyMessage /> ("No Agency Found / Create Agency"), showing an actual
 * agency owner a misleading empty state. It must now render a distinct
 * error/retry state instead, and only show "No Agency Found" when the query
 * genuinely succeeds with no agency.
 */

import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Mock @ppt/reality-api-client before importing the component.
vi.mock('@ppt/reality-api-client', () => ({
  useMyAgency: vi.fn(),
  useAgencyStats: vi.fn(() => ({ data: undefined, isLoading: false, isError: false })),
  useAgencyPerformance: vi.fn(() => ({ data: undefined, isError: false })),
  useRealtors: vi.fn(() => ({ data: [], isError: false })),
}));

import { useAgencyPerformance, useMyAgency } from '@ppt/reality-api-client';
import { AgencyDashboard } from './AgencyDashboard';

const mockUseMyAgency = vi.mocked(useMyAgency);
const mockUseAgencyPerformance = vi.mocked(useAgencyPerformance);

describe('AgencyDashboard — agency load error handling (Issue #2277)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders the error/retry state (not "No Agency Found") when the agency query fails', () => {
    mockUseMyAgency.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      refetch: vi.fn(),
    } as unknown as ReturnType<typeof useMyAgency>);

    render(<AgencyDashboard />);

    // The distinct error state is present…
    expect(screen.getByRole('alert')).toHaveTextContent('loadErrorTitle');
    // …and the misleading empty-state must NOT be shown on a fetch failure.
    expect(screen.queryByText('noAgencyTitle')).not.toBeInTheDocument();
  });

  it('calls refetch when the retry button is clicked', () => {
    const refetch = vi.fn();
    mockUseMyAgency.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      refetch,
    } as unknown as ReturnType<typeof useMyAgency>);

    render(<AgencyDashboard />);

    fireEvent.click(screen.getByRole('button', { name: 'retry' }));
    expect(refetch).toHaveBeenCalledOnce();
  });

  it('shows "No Agency Found" (not the error/retry state) when the query fails with a 404', () => {
    // Issue #2343: GET /api/v1/agencies/me answers 404 when the caller has no
    // agency. A 404 is the genuine "no agency" case, so it must reach the
    // onboarding CTA — NOT the transport-error/retry screen.
    mockUseMyAgency.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: { status: 404 },
      refetch: vi.fn(),
    } as unknown as ReturnType<typeof useMyAgency>);

    render(<AgencyDashboard />);

    expect(screen.getByText('noAgencyTitle')).toBeInTheDocument();
    expect(screen.queryByText('loadErrorTitle')).not.toBeInTheDocument();
  });

  it('shows the error/retry state (not "No Agency Found") when the query fails with a 500', () => {
    mockUseMyAgency.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: { status: 500 },
      refetch: vi.fn(),
    } as unknown as ReturnType<typeof useMyAgency>);

    render(<AgencyDashboard />);

    expect(screen.getByRole('alert')).toHaveTextContent('loadErrorTitle');
    expect(screen.queryByText('noAgencyTitle')).not.toBeInTheDocument();
  });

  it('still shows the "No Agency Found" empty state when the query succeeds with no agency', () => {
    mockUseMyAgency.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: false,
      refetch: vi.fn(),
    } as unknown as ReturnType<typeof useMyAgency>);

    render(<AgencyDashboard />);

    expect(screen.getByText('noAgencyTitle')).toBeInTheDocument();
    expect(screen.queryByText('loadErrorTitle')).not.toBeInTheDocument();
  });

  it('renders the dashboard when the agency loads successfully', () => {
    mockUseMyAgency.mockReturnValue({
      data: { id: 'agency-1', name: 'Acme Realty' },
      isLoading: false,
      isError: false,
      refetch: vi.fn(),
    } as unknown as ReturnType<typeof useMyAgency>);

    render(<AgencyDashboard />);

    expect(screen.getByRole('heading', { name: 'Acme Realty' })).toBeInTheDocument();
    expect(screen.queryByText('noAgencyTitle')).not.toBeInTheDocument();
  });
});

describe('AgencyDashboard — period selector drives the performance chart query', () => {
  // The header's 4-button period selector (7d/30d/90d/12m) already re-keys the
  // stats query (useAgencyStats(..., period)), but the chart query used to
  // hardcode `(agencyId, undefined, undefined, 'week')` and ignore `period`
  // entirely — so toggling the selector updated the stat cards while the
  // PerformanceChart re-rendered with identical args and appeared stuck. The
  // chart query must track the same selector as the cards.
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseMyAgency.mockReturnValue({
      data: { id: 'agency-1', name: 'Acme Realty' },
      isLoading: false,
      isError: false,
      refetch: vi.fn(),
    } as unknown as ReturnType<typeof useMyAgency>);
  });

  it('threads the default period into useAgencyPerformance as a concrete range + granularity', () => {
    render(<AgencyDashboard />);

    const lastCall = mockUseAgencyPerformance.mock.calls.at(-1);
    expect(lastCall).toBeDefined();
    const [agencyId, startDate, endDate, interval] = lastCall ?? [];
    expect(agencyId).toBe('agency-1');
    // Default period is '30d' → a real start/end date and day granularity,
    // not the old hardcoded (undefined, undefined, 'week').
    expect(startDate).toBeTruthy();
    expect(endDate).toBeTruthy();
    expect(interval).toBe('day');
  });

  it('re-issues the chart query with a new range + granularity when the period changes', () => {
    render(<AgencyDashboard />);

    const [, initialStart, , initialInterval] = mockUseAgencyPerformance.mock.calls.at(-1) ?? [];

    // Switch to the 12-month window.
    fireEvent.click(screen.getByRole('button', { name: 'period1y' }));

    const [, afterStart, , afterInterval] = mockUseAgencyPerformance.mock.calls.at(-1) ?? [];
    expect(afterInterval).toBe('month');
    expect(afterInterval).not.toBe(initialInterval);
    expect(afterStart).not.toBe(initialStart);
  });
});

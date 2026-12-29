/**
 * TaxSummaryCard only offers an action when the host actually handles it.
 *
 * The card's footer advertises a "View Full Report" and an "Export Report"
 * action, but both handlers (`onViewFullReport`, `onExport`) are optional. The
 * export action in particular is not backed by the api-server yet (the server
 * computes no rental income/expenses and renders no report files — see the
 * rentals route group), so the dashboard never supplies an `onExport`. An
 * unconditionally rendered button bound to an `undefined` handler is a dead
 * control: it looks clickable but does nothing. The card must hide an action
 * whose handler is absent (the same pattern TaxReportPreview uses for its
 * optional save/close buttons) rather than presenting a no-op.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { TaxSummary } from '../types';
import { TaxSummaryCard } from './TaxSummaryCard';

const summary: TaxSummary = {
  year: 2026,
  ytdIncome: 12000,
  ytdExpenses: 3000,
  ytdNetProfit: 9000,
  estimatedTax: 1800,
  taxRate: 0.2,
  previousYearIncome: 10000,
  previousYearTax: 1500,
  incomeChangePercent: 20,
  currency: 'EUR',
};

describe('TaxSummaryCard', () => {
  it('hides the export action when no onExport handler is provided', () => {
    render(<TaxSummaryCard summary={summary} />);
    expect(screen.queryByRole('button', { name: 'Export Report' })).not.toBeInTheDocument();
  });

  it('hides the view-full-report action when no onViewFullReport handler is provided', () => {
    render(<TaxSummaryCard summary={summary} />);
    expect(screen.queryByRole('button', { name: 'View Full Report' })).not.toBeInTheDocument();
  });

  it('renders each action and wires its handler when provided', () => {
    const onExport = vi.fn();
    const onViewFullReport = vi.fn();
    render(
      <TaxSummaryCard summary={summary} onExport={onExport} onViewFullReport={onViewFullReport} />
    );

    const exportButton = screen.getByRole('button', { name: 'Export Report' });
    const viewButton = screen.getByRole('button', { name: 'View Full Report' });
    fireEvent.click(exportButton);
    fireEvent.click(viewButton);

    expect(onExport).toHaveBeenCalledTimes(1);
    expect(onViewFullReport).toHaveBeenCalledTimes(1);
  });
});

/**
 * Regression test for the agency dashboard number-formatting i18n gap
 * (code-review-reality-web-agency-dashboard-local-formatnumber).
 *
 * The StatsCards "Total views" metric was formatted by a LOCAL `formatNumber`
 * helper that built a compact string by hand:
 *
 *     `${(num / 1000000).toFixed(1)}M`   // 1500000 -> "1.5M"
 *
 * `toFixed` always emits an en-style decimal point and a hardcoded `K`/`M`
 * suffix, so a German / Slovak agency owner saw "1.5M" instead of the
 * locale-correct compact form ("1,5 Mio." / "1,5 mil."). The fix routes the
 * value through `@/lib/format` `formatNumber(value, locale, { notation:
 * 'compact' })`, which follows the active next-intl locale.
 *
 * This test renders the dashboard under the German locale and asserts the
 * metric is compact-formatted for that locale. It fails against the pre-fix
 * component, which emitted the hardcoded "1.5M" regardless of locale.
 */

import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Drive the component under the German locale so the locale-correct compact
// form ("1,5 Mio.") is observable and distinct from the pre-fix "1.5M".
// key->key keeps label assertions stable.
vi.mock('next-intl', () => ({
  useTranslations: () => (key: string) => key,
  useLocale: () => 'de',
}));

// Mock the reality API client: a present agency clears the load guards, and
// a large totalViews forces the compact branch.
vi.mock('@ppt/reality-api-client', () => ({
  useMyAgency: vi.fn(() => ({
    data: { id: 'agency-1', name: 'Test Agency' },
    isLoading: false,
    isError: false,
  })),
  useAgencyStats: vi.fn(() => ({
    data: {
      activeListings: 5,
      totalListings: 8,
      totalViews: 1_500_000,
      totalInquiries: 42,
      conversionRate: 2.5,
      totalRealtors: 3,
      averageDaysOnMarket: 21,
    },
    isLoading: false,
    isError: false,
  })),
  useAgencyPerformance: vi.fn(() => ({ data: [], isError: false })),
  useRealtors: vi.fn(() => ({ data: [], isError: false })),
}));

import { AgencyDashboard } from './AgencyDashboard';

describe('AgencyDashboard — stat number formatting follows the active locale', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders the total-views metric in the locale-correct compact form, not hardcoded "1.5M"', () => {
    render(<AgencyDashboard />);

    // de-DE compact of 1_500_000 -> "1,5 Mio." (comma decimal + localized
    // suffix). Tolerate whitespace variations around the suffix.
    expect(
      screen.getByText((text) => /1,5\s*Mio\./.test(text)),
      'total views should be locale-formatted for de (expected "1,5 Mio.")'
    ).toBeInTheDocument();

    // The pre-fix hardcoded en-style compact form must never reach a DE owner.
    expect(screen.queryByText('1.5M')).not.toBeInTheDocument();
  });
});

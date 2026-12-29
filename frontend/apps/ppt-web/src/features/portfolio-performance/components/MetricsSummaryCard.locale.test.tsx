/// <reference types="vitest/globals" />
/**
 * Locale-awareness regression for `MetricsSummaryCard` currency formatting.
 *
 * Several ppt-web feature components imported `getActiveLocale()` for their
 * date formatting but still passed a hardcoded `'en-US'` to the currency
 * `Intl.NumberFormat`, so a Slovak / Czech / German manager saw US grouping
 * and symbol placement for money regardless of the active UI language.
 *
 * This renders the card under a non-English runtime language (`de`) and
 * asserts the formatted currency follows that locale's conventions (dot digit
 * grouping, trailing symbol) rather than the US form (`€1,234,567`). It fails
 * against the hardcoded `'en-US'` formatter and passes once the formatter uses
 * the active locale.
 */

import { render } from '@testing-library/react';
import i18n from 'i18next';
import { afterEach, describe, expect, it } from 'vitest';
import { MetricsSummaryCard } from './MetricsSummaryCard';

describe('MetricsSummaryCard — locale-aware currency', () => {
  afterEach(async () => {
    // Restore the test-global language so sibling suites keep seeing English.
    await i18n.changeLanguage('en');
  });

  it('formats currency with the active (de) locale, not a hardcoded en-US', async () => {
    await i18n.changeLanguage('de');

    const { container } = render(
      <MetricsSummaryCard title="NOI" value={1234567} format="currency" currency="EUR" />
    );

    // Assert on the locale-distinguishing digit grouping (whitespace- and
    // symbol-placement-independent, so it is robust across ICU versions):
    // `de` groups with dots (`1.234.567`), the hardcoded `en-US` form groups
    // with commas (`1,234,567`).
    const text = container.textContent ?? '';
    expect(text).toContain('1.234.567');
    expect(text).not.toContain('1,234,567');
  });
});

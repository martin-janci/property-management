/**
 * Regression tests for the saved-search filter summary
 * (`code-review-reality-web-saved-search-hardcoded-i18n`).
 *
 * The price-range part of `buildFilterSummary` used to hardcode the `€`
 * glyph and build the string from an ambient `toLocaleString()`, so:
 *   - an open-ended bound rendered the literal artifacts `€0` (no lower
 *     bound) / `€+` (no upper bound) instead of localized "From …" / "Up to …"
 *     copy, and
 *   - the currency glyph was always prefixed (`€1.000`) regardless of the
 *     active locale, where de-DE/cs/sk place it after the number (`1.000 €`).
 *
 * The fix routes each bound through the shared locale-aware `formatPrice`
 * helper and the new `priceRange` / `priceFrom` / `priceUpTo` message keys.
 * These assertions fail against the pre-fix implementation and pass after it.
 */
/// <reference types="vitest/globals" />

import type { SavedSearch } from '@ppt/reality-api-client';
import { describe, expect, it } from 'vitest';
import { buildFilterSummary } from './page';

// Fake translator mirroring the `pages.savedSearches` catalog shape.
const t = (key: string, values?: Record<string, string | number>): string => {
  switch (key) {
    case 'forSale':
      return 'For Sale';
    case 'forRent':
      return 'For Rent';
    case 'allListings':
      return 'All listings';
    case 'priceRange':
      return `${values?.min} – ${values?.max}`;
    case 'priceFrom':
      return `From ${values?.price}`;
    case 'priceUpTo':
      return `Up to ${values?.price}`;
    default:
      return key;
  }
};

function filters(overrides: Partial<SavedSearch['filters']>): SavedSearch['filters'] {
  return overrides as SavedSearch['filters'];
}

describe('buildFilterSummary price range', () => {
  it('renders a localized "Up to" for an upper-bound-only search (no €0 artifact)', () => {
    const summary = buildFilterSummary(filters({ priceMax: 2000 }), 'en', t);
    expect(summary).not.toContain('€0');
    expect(summary).toContain('Up to');
  });

  it('renders a localized "From" for a lower-bound-only search (no €+ artifact)', () => {
    const summary = buildFilterSummary(filters({ priceMin: 1500 }), 'en', t);
    expect(summary).not.toContain('€+');
    expect(summary).toContain('From');
  });

  it('places the € glyph per the active locale (de-DE puts it after the amount)', () => {
    const summary = buildFilterSummary(filters({ priceMin: 1000, priceMax: 2000000 }), 'de', t);
    // de-DE currency formatting: "2.000.000 €" (glyph trails the digits).
    expect(summary).toMatch(/\d\s?€/);
    expect(summary).toContain('2.000.000');
  });

  it('still returns the translated all-listings fallback for an empty filter set', () => {
    expect(buildFilterSummary(filters({}), 'en', t)).toBe('All listings');
  });
});

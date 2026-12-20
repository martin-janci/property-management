import { describe, expect, it } from 'vitest';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import { locales } from './config';

// Regression guard for issue #3502 (follow-up to PR #3489): the price-map
// transaction-type toggle was migrated to the @ppt/ui-kit SegmentedControl
// but its option labels were hardcoded Slovak literals ("Predaj"/"Prenájom").
// They now route through next-intl (`pages.priceMap.sale` / `.rent`). If any
// supported locale is missing one of these keys, next-intl leaks the raw key
// (or English) to that locale's users on the price-map toggle.
// This test fails on `main` (pre-extraction the keys did not exist).

const messages: Record<string, Record<string, unknown>> = { cs, de, en, hu, pl, sk };

// Toggle option labels expected directly under pages.priceMap — one per
// TransactionType variant rendered in the SegmentedControl.
const TOGGLE_KEYS = ['sale', 'rent'] as const;

// Full set of user-visible strings the price-map page renders through
// next-intl. Regression guard for the "hardcoded sk" finding: the page
// (src/app/[locale]/price-map/page.tsx) previously inlined Slovak literals
// for the property-type chips, map/overview empty+error+loading states, the
// legend buckets, the per-district insight + detail labels and the CTA, so a
// German/Czech/… visitor saw Slovak copy regardless of their active locale.
// Every label now routes through `pages.priceMap.*`; this list fails on
// `main` (the keys did not exist) and must stay non-empty in all six locales
// or next-intl leaks the raw key / English fallback to that locale.
const PAGE_KEYS = [
  'loading',
  'loadError',
  'noData',
  'noGeometry',
  'mapAriaLabel',
  'legendTitle',
  'legendUnder',
  'legendRange',
  'legendOver',
  'propertyAll',
  'propertyApartment',
  'propertyHouse',
  'propertyLand',
  'overviewTitle',
  'backToOverview',
  'viewListings',
  'clickHint',
  'insightAvgPrice',
  'insightDearest',
  'insightTrending',
  'activeListings',
  'detailAvgPrice',
  'detailTrend',
  'locationsCount',
  'qoq',
] as const;

// Keys whose ICU value carries a named placeholder the page supplies at
// render time — asserting the token is present stops a translation from
// silently dropping the interpolated value (e.g. the € amount or count).
const PLACEHOLDER_KEYS: Record<string, string[]> = {
  legendUnder: ['{price}'],
  legendOver: ['{price}'],
  legendRange: ['{from}', '{to}'],
  locationsCount: ['{count}'],
  qoq: ['{value}'],
};

function priceMapNode(locale: string): Record<string, unknown> {
  const pages = messages[locale].pages as Record<string, unknown> | undefined;
  return (pages?.priceMap ?? {}) as Record<string, unknown>;
}

describe('pages.priceMap toggle i18n coverage', () => {
  it('ships a messages file for every configured locale', () => {
    for (const locale of locales) {
      expect(messages[locale], `missing messages/${locale}.json`).toBeDefined();
    }
  });

  for (const locale of locales) {
    it(`locale ${locale} defines every SegmentedControl toggle label as a non-empty string`, () => {
      const node = priceMapNode(locale);
      for (const key of TOGGLE_KEYS) {
        expect(typeof node[key], `pages.priceMap.${key} missing in ${locale}`).toBe('string');
        expect(
          (node[key] as string).length,
          `pages.priceMap.${key} empty in ${locale}`
        ).toBeGreaterThan(0);
      }
    });
  }

  for (const locale of locales) {
    it(`locale ${locale} defines every price-map page label as a non-empty string`, () => {
      const node = priceMapNode(locale);
      for (const key of PAGE_KEYS) {
        expect(typeof node[key], `pages.priceMap.${key} missing in ${locale}`).toBe('string');
        expect(
          (node[key] as string).length,
          `pages.priceMap.${key} empty in ${locale}`
        ).toBeGreaterThan(0);
      }
    });

    it(`locale ${locale} keeps the ICU placeholders the page interpolates`, () => {
      const node = priceMapNode(locale);
      for (const [key, tokens] of Object.entries(PLACEHOLDER_KEYS)) {
        const value = node[key] as string;
        for (const token of tokens) {
          expect(value, `pages.priceMap.${key} missing "${token}" in ${locale}`).toContain(token);
        }
      }
    });
  }
});

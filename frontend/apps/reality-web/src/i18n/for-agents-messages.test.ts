import { describe, expect, it } from 'vitest';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import { locales } from './config';

// Regression guard for the for-agents landing page i18n extraction: the
// agent/realtor-facing marketing page (/for-agents) previously hardcoded Slovak
// literals for its hero CTAs, feature cards, pricing plans and closing CTA band
// (only the hero badge/title/intro went through next-intl). en/cs/de/pl/hu
// visitors therefore saw Slovak copy on this 6-language portal. This test fails
// on `main` (pre-extraction the keys below did not exist) and passes once every
// supported locale carries the full `pages.forAgents` message set.

const messages: Record<string, Record<string, unknown>> = { cs, de, en, hu, pl, sk };

// Flat string keys expected directly under `pages.forAgents` in every locale.
const STRING_KEYS: readonly string[] = [
  // Pre-existing chrome (kept) — the section headings the page now consumes.
  'features',
  'pricing',
  'heroTitle',
  'heroBadge',
  'heroIntro',
  // Hero CTAs.
  'heroCtaPrimary',
  'heroCtaSecondary',
  // Feature cards.
  'featureListingsTitle',
  'featureListingsDesc',
  'featureLeadsTitle',
  'featureLeadsDesc',
  'featureAnalyticsTitle',
  'featureAnalyticsDesc',
  'featureCrmTitle',
  'featureCrmDesc',
  'featureBrandTitle',
  'featureBrandDesc',
  'featureTeamTitle',
  'featureTeamDesc',
  // Pricing.
  'pricingSubtitle',
  'pricingPopularBadge',
  'pricePeriodMonth',
  'planStarterName',
  'planProName',
  'planAgencyName',
  'planCta',
  // Closing CTA band.
  'ctaTitle',
  'ctaIntro',
  'ctaButton',
];

// Keys whose value is a non-empty array of non-empty strings (plan bullet lists).
const ARRAY_KEYS: readonly string[] = [
  'planStarterFeatures',
  'planProFeatures',
  'planAgencyFeatures',
];

function forAgentsNode(locale: string): Record<string, unknown> {
  const pages = messages[locale].pages as Record<string, unknown> | undefined;
  return (pages?.forAgents ?? {}) as Record<string, unknown>;
}

describe('for-agents landing page i18n coverage', () => {
  it('every supported locale has a message file loaded', () => {
    for (const locale of locales) {
      expect(messages[locale], `missing messages for locale "${locale}"`).toBeDefined();
    }
  });

  for (const locale of locales) {
    describe(`locale: ${locale}`, () => {
      it('defines all pages.forAgents string keys as non-empty strings', () => {
        const node = forAgentsNode(locale);
        for (const key of STRING_KEYS) {
          expect(typeof node[key], `pages.forAgents.${key} missing in ${locale}`).toBe('string');
          expect(
            (node[key] as string).length,
            `pages.forAgents.${key} empty in ${locale}`
          ).toBeGreaterThan(0);
        }
      });

      it('defines all pages.forAgents plan-feature keys as non-empty string arrays', () => {
        const node = forAgentsNode(locale);
        for (const key of ARRAY_KEYS) {
          const value = node[key];
          expect(Array.isArray(value), `pages.forAgents.${key} not an array in ${locale}`).toBe(
            true
          );
          const arr = value as unknown[];
          expect(arr.length, `pages.forAgents.${key} empty in ${locale}`).toBeGreaterThan(0);
          for (const item of arr) {
            expect(typeof item, `pages.forAgents.${key} has non-string item in ${locale}`).toBe(
              'string'
            );
            expect(
              (item as string).length,
              `pages.forAgents.${key} has empty item in ${locale}`
            ).toBeGreaterThan(0);
          }
        }
      });
    });
  }

  it('exposes the exact same string-key set in every locale (parity)', () => {
    const reference = [...STRING_KEYS].sort();
    for (const locale of locales) {
      const node = forAgentsNode(locale);
      const actual = STRING_KEYS.filter((k) => typeof node[k] === 'string').sort();
      expect(actual, `pages.forAgents string-key drift in ${locale}`).toEqual(reference);
    }
  });
});

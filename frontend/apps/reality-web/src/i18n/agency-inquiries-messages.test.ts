import { describe, expect, it } from 'vitest';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import { locales } from './config';

// Regression guard for the Agency Inquiries page i18n extraction: the
// /agency/inquiries page renders its header, filter chips, state messages and
// the "view listing" link via next-intl (`agencyInquiries.*`). If any
// supported locale is missing one of these keys, next-intl leaks the raw key
// (or the fallback locale) to that locale's users on this 6-language portal.
//
// The buyer-facing /inquiries page already has such a guard
// (`inquiries-messages.test.ts`, namespace `pages.inquiries`); the
// agency-facing namespace had none, so locale drift in `agencyInquiries` could
// ship unnoticed. This test closes that gap.

const messages: Record<string, Record<string, unknown>> = { cs, de, en, hu, pl, sk };

// Flat keys expected directly under agencyInquiries.
const CHROME_KEYS = ['title', 'subtitle', 'loading', 'loadError', 'empty', 'viewListing'] as const;

// Keys under agencyInquiries.status — the filter chips. Includes the synthetic
// `all` value alongside every InquiryStatus variant.
const STATUS_KEYS = ['all', 'pending', 'responded', 'scheduled', 'completed', 'cancelled'] as const;

function agencyInquiriesNode(locale: string): Record<string, unknown> {
  return (messages[locale].agencyInquiries ?? {}) as Record<string, unknown>;
}

describe('agencyInquiries i18n coverage', () => {
  it('every supported locale has a message file loaded', () => {
    for (const locale of locales) {
      expect(messages[locale], `missing messages for locale "${locale}"`).toBeDefined();
    }
  });

  for (const locale of locales) {
    describe(`locale: ${locale}`, () => {
      it('defines all Agency Inquiries chrome keys as non-empty strings', () => {
        const node = agencyInquiriesNode(locale);
        for (const key of CHROME_KEYS) {
          expect(typeof node[key], `agencyInquiries.${key} missing in ${locale}`).toBe('string');
          expect(
            (node[key] as string).length,
            `agencyInquiries.${key} empty in ${locale}`
          ).toBeGreaterThan(0);
        }
      });

      it('defines a status filter label for every variant (plus `all`)', () => {
        const status = (agencyInquiriesNode(locale).status ?? {}) as Record<string, unknown>;
        for (const key of STATUS_KEYS) {
          expect(typeof status[key], `agencyInquiries.status.${key} missing in ${locale}`).toBe(
            'string'
          );
          expect(
            (status[key] as string).length,
            `agencyInquiries.status.${key} empty in ${locale}`
          ).toBeGreaterThan(0);
        }
      });
    });
  }
});

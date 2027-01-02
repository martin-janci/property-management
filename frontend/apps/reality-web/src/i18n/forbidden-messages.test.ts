import { describe, expect, it } from 'vitest';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import { locales } from './config';

// Regression guard for the 403 page i18n extraction (code-review finding:
// reality-web `[locale]/forbidden/page.tsx` rendered hardcoded English strings
// — "Access denied", the permission description, and "Back to home" — passed
// straight to `StateView` instead of going through next-intl. On a 6-language
// portal cs/de/hu/pl/sk visitors saw English copy on the 403 page, unlike the
// sibling `not-found.tsx` which already resolves `getTranslations('notFound')`.
// The page now resolves `getTranslations('forbidden')`. If any supported
// locale is missing one of these keys, next-intl leaks the raw key (or the
// fallback locale) to that locale's users. This test fails on `dev`
// (pre-extraction the `forbidden` namespace did not exist).

const messages: Record<string, Record<string, unknown>> = { cs, de, en, hu, pl, sk };

// Flat keys expected directly under the `forbidden` namespace.
const FORBIDDEN_KEYS = ['title', 'description', 'home'] as const;

function forbiddenNode(locale: string): Record<string, unknown> {
  return (messages[locale].forbidden ?? {}) as Record<string, unknown>;
}

describe('forbidden.* 403-page i18n coverage', () => {
  it('every supported locale has a message file loaded', () => {
    for (const locale of locales) {
      expect(messages[locale], `missing messages for locale "${locale}"`).toBeDefined();
    }
  });

  for (const locale of locales) {
    describe(`locale: ${locale}`, () => {
      it('defines all forbidden keys as non-empty strings', () => {
        const node = forbiddenNode(locale);
        for (const key of FORBIDDEN_KEYS) {
          expect(typeof node[key], `forbidden.${key} missing in ${locale}`).toBe('string');
          expect(
            (node[key] as string).length,
            `forbidden.${key} empty in ${locale}`
          ).toBeGreaterThan(0);
        }
      });
    });
  }
});

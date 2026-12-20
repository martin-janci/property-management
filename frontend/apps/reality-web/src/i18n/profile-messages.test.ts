import { describe, expect, it } from 'vitest';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import { locales } from './config';

// Cross-locale parity guard for the signed-in profile page
// (`/[locale]/profile`, code-review-reality-web-profile-pages-i18n-gap).
//
// The page renders ALL of its copy — tab labels, stat-rail labels, listing
// status badges, the listings/activity/reviews empty states, the loading and
// error strings, and the settings description — via
// `useTranslations('pages.profile')`. `../app/[locale]/profile/page.test.tsx`
// already pins the complementary half (the component reads keys, not hardcoded
// Slovak literals). This test pins that every supported locale actually defines
// the whole `pages.profile` key set as non-empty strings, with identical key
// sets across locales. If a locale drops a key, next-intl leaks the raw key (or
// silently falls back to the default locale) to that locale's users on a
// 6-language portal.
//
// This mirrors the sibling profile guards already in place — `pages.agentProfile`
// (agent-profile-messages.test.ts), `pages.agencyProfile`
// (agency-profile-messages.test.ts) and `pages.realtorProfile`
// (realtor-workspace-messages.test.ts) — closing the last unguarded profile
// namespace. The finding is already resolved on `dev` (every key is present);
// this guard prevents the gap from reopening.

const messages: Record<string, Record<string, unknown>> = { cs, de, en, hu, pl, sk };

/** Flatten a nested message subtree into dotted leaf keys → string values. */
function flattenStrings(
  node: unknown,
  prefix = '',
  out: Record<string, unknown> = {}
): Record<string, unknown> {
  if (node && typeof node === 'object' && !Array.isArray(node)) {
    for (const [key, value] of Object.entries(node as Record<string, unknown>)) {
      flattenStrings(value, prefix ? `${prefix}.${key}` : key, out);
    }
  } else {
    out[prefix] = node;
  }
  return out;
}

function profileNode(locale: string): Record<string, unknown> {
  const pages = messages[locale].pages as Record<string, unknown> | undefined;
  return flattenStrings(pages?.profile ?? {});
}

describe('pages.profile i18n coverage', () => {
  it('every supported locale has a message file loaded', () => {
    for (const locale of locales) {
      expect(messages[locale], `missing messages for locale "${locale}"`).toBeDefined();
    }
  });

  // The Slovak file is the authoring reference; its key set is the contract.
  const referenceKeys = Object.keys(profileNode('sk')).sort();

  it('defines a non-empty pages.profile namespace', () => {
    expect(referenceKeys.length).toBeGreaterThan(0);
  });

  for (const locale of locales) {
    describe(`locale: ${locale}`, () => {
      it('defines every pages.profile key as a non-empty string', () => {
        const node = profileNode(locale);
        for (const key of referenceKeys) {
          expect(typeof node[key], `pages.profile.${key} missing in ${locale}`).toBe('string');
          expect(
            (node[key] as string).length,
            `pages.profile.${key} empty in ${locale}`
          ).toBeGreaterThan(0);
        }
      });

      it('exposes the exact same key set as the reference (parity)', () => {
        const actual = Object.keys(profileNode(locale)).sort();
        expect(actual, `pages.profile key set drift in ${locale}`).toEqual(referenceKeys);
      });
    });
  }

  it('keeps load-bearing interpolation markup in every locale', () => {
    for (const locale of locales) {
      const node = profileNode(locale);
      // `listings.rooms` interpolates {count}; a locale that drops it breaks the
      // rendered "N rooms" string.
      expect(node['listings.rooms'] as string, `listings.rooms {count} in ${locale}`).toMatch(
        /\{count\}/
      );
      // `settings.description` uses the <account>…</account> rich-text tag that
      // `t.rich` replaces with a <Link>; dropping it drops the account link.
      expect(
        node['settings.description'] as string,
        `settings.description <account> tag in ${locale}`
      ).toMatch(/<account>.*<\/account>/);
    }
  });
});

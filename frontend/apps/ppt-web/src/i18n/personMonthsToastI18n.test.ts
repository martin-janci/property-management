/// <reference types="vitest/globals" />
/**
 * Person-months action-toast i18n regression (code-review follow-up to
 * code-review-ppt-web-core-route-group-toast-i18n).
 *
 * The person-months route group (`routes/groups/person-months.tsx`) raises
 * success/error toasts from its mutation handlers — bulk upsert, single
 * upsert, delete, and the UC-10 resident-submission approve/reject flow. Every
 * one of those `showToast({ title, message })` fields must be driven by a
 * react-i18next key that exists in all six shipped locale bundles, so a
 * manager on sk/cs/de/pl/hu never sees an English toast.
 *
 * Two of the toast keys used here (the UC-10 submission approve/reject/decide
 * toasts) were added after the original route-group i18n sweep and are not in
 * `routeGroupToastI18n.test.ts`'s required-key list, so they are locked here.
 *
 * This locks the fix in two ways:
 *
 *  1. Key presence — every person-months toast key must exist, and be a
 *     non-empty string, in all six locale bundles. A key absent from a non-en
 *     bundle degrades silently (react-i18next falls back to en.json via
 *     `fallbackLng`), so only an explicit assertion catches it. Plural keys
 *     (e.g. `personMonths.submissions.title`) are matched via their
 *     i18next suffix forms (`_one`, `_few`, `_many`, `_other`, …).
 *  2. Source guard — the person-months route module must not carry an inline
 *     English `defaultValue` fallback on its toasts. A `t('key', {
 *     defaultValue: 'English copy' })` fallback is a hardcoded non-i18n string
 *     that the toast renders whenever the key is ever dropped from the loaded
 *     catalog, so toasts must resolve purely through the catalog instead.
 *
 * The source guard fails on the pre-fix tree (12 `defaultValue` fallbacks
 * present) and passes once every toast goes through a translation key that is
 * defined in all six locales.
 */

import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';

type Json = Record<string, unknown>;

const BUNDLES: Record<string, Json> = { en, sk, cs, de, pl, hu };

function getPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, part) => {
    if (acc === null || typeof acc !== 'object') return undefined;
    return (acc as Json)[part];
  }, obj);
}

/** i18next plural suffixes — a plural key ships as `<key>_<suffix>`, never bare. */
const PLURAL_SUFFIXES = ['_zero', '_one', '_two', '_few', '_many', '_other'];

/** A key resolves if it exists directly or as any plural suffix form. */
function resolvesNonEmpty(bundle: Json, key: string): boolean {
  const direct = getPath(bundle, key);
  if (typeof direct === 'string' && direct.trim().length > 0) return true;
  return PLURAL_SUFFIXES.some((suffix) => {
    const value = getPath(bundle, key + suffix);
    return typeof value === 'string' && value.trim().length > 0;
  });
}

/**
 * Every i18n key the person-months toasts resolve. `common.*` carries the
 * shared one-word status titles; `personMonths.*` the domain copy; the
 * `personMonths.submissions.*` keys back the UC-10 approve/reject toasts.
 * `submissions.title` is plural.
 */
const REQUIRED_TOAST_KEYS: string[] = [
  // shared status titles
  'common.saved',
  'common.deleted',
  'common.saveFailed',
  'common.deleteFailed',
  // bulk / single upsert + delete
  'personMonths.unitsUpdated',
  'personMonths.bulkFailedTitle',
  'personMonths.bulkFailed',
  'personMonths.saved',
  'personMonths.saveFailed',
  'personMonths.entryRemoved',
  'personMonths.deleteFailed',
  // UC-10 resident submission approve / reject / decide
  'personMonths.submissions.approvedToast',
  'personMonths.submissions.rejectedToast',
  'personMonths.submissions.decideFailed',
];

/**
 * Resolve the ppt-web package root from the test's working directory. Vitest
 * runs with cwd at the package dir; walk upward until `src/routes/groups` is
 * found so the guard is robust to being launched from the workspace root.
 */
function routeGroupsDir(): string {
  let dir = process.cwd();
  for (let i = 0; i < 6; i++) {
    const candidate = resolve(dir, 'src/routes/groups');
    if (existsSync(candidate)) return candidate;
    const apps = resolve(dir, 'apps/ppt-web/src/routes/groups');
    if (existsSync(apps)) return apps;
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  throw new Error(`could not locate src/routes/groups from cwd ${process.cwd()}`);
}

describe('person-months action toast i18n', () => {
  it('covers exactly the six shipped locale bundles', () => {
    expect(Object.keys(BUNDLES).sort()).toEqual(['cs', 'de', 'en', 'hu', 'pl', 'sk']);
  });

  for (const [locale, bundle] of Object.entries(BUNDLES)) {
    describe(`locale: ${locale}`, () => {
      for (const path of REQUIRED_TOAST_KEYS) {
        it(`defines a non-empty ${path}`, () => {
          expect(
            resolvesNonEmpty(bundle, path),
            `${path} missing (or empty) in ${locale}.json`
          ).toBe(true);
        });
      }
    });
  }

  describe('source guard: toasts resolve purely through the catalog', () => {
    it('person-months.tsx carries no inline English defaultValue fallback', () => {
      const source = readFileSync(resolve(routeGroupsDir(), 'person-months.tsx'), 'utf8');
      const matches = source.match(/defaultValue:/g) ?? [];
      expect(
        matches,
        `person-months.tsx still hardcodes ${matches.length} toast defaultValue fallback(s) — drop them and rely on the locale catalogs`
      ).toEqual([]);
    });
  });
});

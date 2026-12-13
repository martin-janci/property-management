/// <reference types="vitest/globals" />
/**
 * DocumentSharePanel i18n regression guard.
 *
 * The web inline share panel (`features/documents/components/DocumentSharePanel.tsx`)
 * once shipped with hardcoded ENGLISH user-facing copy — the "New share" title,
 * the `uuid-of-user` / `e.g. manager` / `Min. 4 characters` placeholders, the
 * "Password protect" / "days" labels, the "No active shares yet." / "Active
 * shares" list chrome, the create/revoke/copy buttons, and every success/error
 * toast ("Copy failed", "Share created", "Public link copied.", …). That left a
 * Slovak-primary session showing the share panel entirely in English, while the
 * sibling MoveFolderDialog and the documents toast hooks hardcoded Slovak — the
 * documents feature mixed two hardcoded languages (see
 * code-review-ppt-web-ui-sharepanel-i18n and its sibling
 * code-review-ppt-web-ui-documents-toast-hardcoded-mixed-locale).
 *
 * The component has since been migrated to the `documents.share.*` namespace.
 * This guard locks it so the English copy cannot creep back, exactly like the
 * MoveFolderDialog / folder-tree-toast guards:
 *
 *  1. Key presence — every key the panel resolves must exist, and be a
 *     non-empty string, in all six shipped locale bundles. The pluralised
 *     `documents.share.days` is asserted via its universal `_one` / `_other`
 *     CLDR categories (every locale defines both; `_few` / `_many` are
 *     locale-specific extras not required here).
 *  2. Source guard — `DocumentSharePanel.tsx` must drive its copy through
 *     `t(...)` (react-i18next imported and used) and must not assign a bare
 *     human-readable string literal to an `aria-label` / `title` /
 *     `placeholder` attribute.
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

/**
 * Every translation key DocumentSharePanel.tsx resolves. Keep this list in sync
 * with the component — a key dropped from the source but left here still passes
 * (the bundle keeps the string), but a key added to the component and missing
 * from a bundle is caught below.
 */
const REQUIRED_KEYS: string[] = [
  // share-type chip labels
  'documents.share.type.user',
  'documents.share.type.role',
  'documents.share.type.building',
  'documents.share.type.link',
  // create-form validation errors
  'documents.share.errors.userIdRequired',
  'documents.share.errors.userIdInvalid',
  'documents.share.errors.roleRequired',
  'documents.share.errors.passwordTooShort',
  'documents.share.errors.expiryTooShort',
  'documents.share.errors.createFailed',
  // create-form chrome + fields
  'documents.share.newShare',
  'documents.share.userId',
  'documents.share.userIdPlaceholder',
  'documents.share.mustBeUuid',
  'documents.share.roleName',
  'documents.share.roleNamePlaceholder',
  'documents.share.passwordProtect',
  'documents.share.password',
  'documents.share.passwordPlaceholder',
  'documents.share.setExpiry',
  'documents.share.creating',
  'documents.share.create',
  // pluralised expiry-days unit (one + other are the universal CLDR categories
  // every locale defines; few/many are locale-specific extras)
  'documents.share.days_one',
  'documents.share.days_other',
  // share list + copy/revoke flow
  'documents.share.empty',
  'documents.share.activeShares',
  'documents.share.roleLabel',
  'documents.share.userLabel',
  'documents.share.expires',
  'documents.share.copyLink',
  'documents.share.revoke',
  'documents.share.linkCopied',
  'documents.share.copyFailed',
  'documents.share.copyFailedMessage',
  'documents.share.revoked',
  'documents.share.revokeFailed',
  'documents.share.revokeFailedMessage',
  'documents.share.revokeConfirmTitle',
  'documents.share.revokeConfirmMessage',
  // panel header + fetch states
  'documents.share.title',
  'documents.share.loading',
  'documents.share.loadError',
  // create success toast
  'documents.share.created',
  'documents.share.publicLinkCopied',
  'documents.share.linkMessage',
  // toggle aria-labels
  'aria.enablePasswordProtection',
  'aria.enableExpiry',
  'aria.expiryDays',
  // shared confirmation-dialog button copy
  'common.cancel',
];

/**
 * Resolve the panel component path from the test's working directory. Vitest
 * runs with cwd at the package dir; walk upward until the component is found so
 * the guard is robust to being launched from the workspace root.
 */
function documentSharePanelSourcePath(): string {
  const rel = 'src/features/documents/components/DocumentSharePanel.tsx';
  let dir = process.cwd();
  for (let i = 0; i < 6; i++) {
    const candidate = resolve(dir, rel);
    if (existsSync(candidate)) return candidate;
    const apps = resolve(dir, `apps/ppt-web/${rel}`);
    if (existsSync(apps)) return apps;
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  throw new Error(`could not locate ${rel} from cwd ${process.cwd()}`);
}

describe('DocumentSharePanel i18n', () => {
  it('covers exactly the six shipped locale bundles', () => {
    expect(Object.keys(BUNDLES).sort()).toEqual(['cs', 'de', 'en', 'hu', 'pl', 'sk']);
  });

  for (const [locale, bundle] of Object.entries(BUNDLES)) {
    describe(`locale: ${locale}`, () => {
      for (const path of REQUIRED_KEYS) {
        it(`defines a non-empty ${path}`, () => {
          const value = getPath(bundle, path);
          expect(value, `${path} missing in ${locale}.json`).toBeTypeOf('string');
          expect((value as string).trim().length).toBeGreaterThan(0);
        });
      }
    });
  }

  describe('source guard: DocumentSharePanel.tsx must not hardcode user-facing copy', () => {
    const source = readFileSync(documentSharePanelSourcePath(), 'utf8');

    it('imports and uses react-i18next', () => {
      expect(source, 'DocumentSharePanel.tsx must import useTranslation').toMatch(/useTranslation/);
      const calls = source.match(/\bt\(/g) ?? [];
      expect(
        calls.length,
        'DocumentSharePanel.tsx resolves no translation keys — copy is not going through t(...)'
      ).toBeGreaterThan(0);
    });

    it('assigns no bare string literal to an aria-label / title / placeholder', () => {
      // A translated attribute reads `aria-label={t(...)}`; a hardcoded one
      // reads `aria-label="Password protect"`. The pattern requires at least
      // one letter inside the quotes so an empty attribute is allowed.
      const matches = source.match(/\b(?:aria-label|title|placeholder)=["'][^"']*[A-Za-z]/g) ?? [];
      expect(
        matches,
        `DocumentSharePanel.tsx hardcodes an aria-label/title/placeholder literal (${matches.length} occurrence(s)) — route to t(...)`
      ).toEqual([]);
    });
  });
});

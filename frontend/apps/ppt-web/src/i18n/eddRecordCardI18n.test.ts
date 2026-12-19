/// <reference types="vitest/globals" />
/**
 * `aml.edd.card.*` namespace i18n key-presence regression.
 *
 * The EDD (Enhanced Due Diligence) record card
 * (`src/features/compliance/components/EddRecordCard.tsx`) shipped with
 * hardcoded English literals for its heading, status badge, section titles,
 * document status labels, meta labels and action buttons ("Enhanced Due
 * Diligence", "Source Information", "Required Documents", "Upload Document",
 * "Complete EDD", "No compliance notes recorded.", the
 * required/in_progress/pending_documents/under_review/completed/expired status
 * labels, the pending/verified/rejected/expired document-status labels, …)
 * instead of going through react-i18next like the rest of the compliance
 * feature — the sibling AML cards and dialogs were already fully localized, but
 * this card was not. Non-English managers saw English text inside every EDD
 * record card, invisible to typecheck + lint because the literals were valid
 * JSX.
 *
 * The strings now live under the `aml.edd.card` namespace and are consumed via
 * `t('aml.edd.card.*')`. This test locks it in: every leaf key present under
 * `aml.edd.card` in `en.json` must exist — and be a non-empty string — in all
 * six shipped locale bundles. It fails on `main` (the namespace does not exist
 * in any bundle) and passes once the block is added to all six. Mirrors
 * `dsaReportCardI18n.test.ts` (#2847).
 */

import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';

type Json = Record<string, unknown>;

const BUNDLES: Record<string, Json> = { en, sk, cs, de, pl, hu };

/** Dotted leaf-key paths reachable from a nested object. */
function leafPaths(obj: unknown, prefix = ''): string[] {
  if (obj === null || typeof obj !== 'object') return [prefix];
  return Object.entries(obj as Json).flatMap(([k, v]) =>
    leafPaths(v, prefix ? `${prefix}.${k}` : k)
  );
}

function getPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, part) => {
    if (acc === null || typeof acc !== 'object') return undefined;
    return (acc as Json)[part];
  }, obj);
}

/** The full set of aml.edd.card.* leaf-key paths, from en.json. */
const CARD_PATHS: string[] = leafPaths(
  (en as Json).aml &&
    ((en as Json).aml as Json).edd &&
    (((en as Json).aml as Json).edd as Json).card,
  'aml.edd.card'
);

describe('aml.edd.card.* i18n keys', () => {
  it('covers exactly the six shipped locale bundles', () => {
    expect(Object.keys(BUNDLES).sort()).toEqual(['cs', 'de', 'en', 'hu', 'pl', 'sk']);
  });

  it('reference key set includes the card title, status labels, doc-status labels and actions', () => {
    expect(CARD_PATHS).toEqual(
      expect.arrayContaining([
        'aml.edd.card.title',
        'aml.edd.card.status.required',
        'aml.edd.card.status.in_progress',
        'aml.edd.card.status.pending_documents',
        'aml.edd.card.status.under_review',
        'aml.edd.card.status.completed',
        'aml.edd.card.status.expired',
        'aml.edd.card.docStatus.pending',
        'aml.edd.card.docStatus.verified',
        'aml.edd.card.docStatus.rejected',
        'aml.edd.card.docStatus.expired',
        'aml.edd.card.sourceInformation',
        'aml.edd.card.requiredDocuments',
        'aml.edd.card.complianceNotes',
        'aml.edd.card.noNotes',
        'aml.edd.card.uploadDocument',
        'aml.edd.card.addNote',
        'aml.edd.card.completeEdd',
      ])
    );
  });

  for (const [locale, bundle] of Object.entries(BUNDLES)) {
    describe(`locale: ${locale}`, () => {
      for (const path of CARD_PATHS) {
        it(`defines a non-empty ${path}`, () => {
          const value = getPath(bundle, path);
          expect(value, `${path} missing in ${locale}.json`).toBeTypeOf('string');
          expect((value as string).trim().length).toBeGreaterThan(0);
        });
      }
    });
  }

  it('keeps every locale in lockstep — no locale has missing aml.edd.card keys', () => {
    for (const [locale, bundle] of Object.entries(BUNDLES)) {
      const present = CARD_PATHS.filter((p) => typeof getPath(bundle, p) === 'string');
      expect(present, `${locale}.json aml.edd.card-key set drifted from the reference`).toEqual(
        CARD_PATHS
      );
    }
  });

  it('preserves the {{date}} interpolation placeholder on date-bearing keys', () => {
    const dateKeys = [
      'aml.edd.card.initiated',
      'aml.edd.card.nextReview',
      'aml.edd.card.expires',
      'aml.edd.card.completedOn',
    ];
    for (const [locale, bundle] of Object.entries(BUNDLES)) {
      for (const key of dateKeys) {
        const value = getPath(bundle, key) as string;
        expect(value, `${locale}.json ${key} lost its {{date}} placeholder`).toContain('{{date}}');
      }
    }
  });
});

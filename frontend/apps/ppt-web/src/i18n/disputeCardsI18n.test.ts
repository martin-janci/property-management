/// <reference types="vitest/globals" />
/**
 * Dispute cards i18n regression guard
 * (code-review finding: ppt-web disputes feature cards rendered hardcoded,
 * non-i18n English copy instead of routing it through react-i18next).
 *
 * The three summary cards in `features/disputes/components` —
 * `DisputeCard`, `ResolutionCard` and `ActionItemCard` — render every
 * user-facing string through `t(...)`, with the enum labels resolved via the
 * key maps in `utils/labels.ts`. This test locks that in two complementary
 * ways (the same shape as `financialReportsExportI18n.test.ts`):
 *
 *  1. Key presence — every key the cards consume resolves to a non-empty
 *     string in all six shipped `messages/{en,sk,cs,de,pl,hu}.json` bundles.
 *     Count-driven keys are checked through their CLDR plural variants
 *     (`_one`/`_other`, plus `_few`/`_many` for the Slavic bundles).
 *
 *  2. Source guard — each card routes its copy through `t(...)` and carries
 *     none of the distinctive English phrases that would reappear verbatim in
 *     the source if the copy were re-inlined as a hardcoded JSX literal. Both
 *     halves fail on a tree that hardcodes the English strings and pass once
 *     the copy is routed through react-i18next.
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

/** Slavic bundles additionally carry the `_few` / `_many` CLDR categories. */
const SLAVIC = new Set(['sk', 'cs', 'pl']);

function getPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, part) => {
    if (acc === null || typeof acc !== 'object') return undefined;
    return (acc as Json)[part];
  }, obj);
}

function nonEmptyString(value: unknown): boolean {
  return typeof value === 'string' && value.trim().length > 0;
}

/**
 * Plain (non-count) keys the three cards consume through `t('<key>')`,
 * including the enum labels resolved via `utils/labels.ts`.
 */
const REQUIRED_KEYS = [
  // DisputeCard — static copy
  'disputes.today',
  'disputes.view',
  'disputes.manage',
  'disputes.priorityWithLabel',
  'disputes.filedByName',
  'disputes.assignedToName',
  // DisputeCard — disputeStatusKeys
  'disputes.statusFiled',
  'disputes.statusUnderReview',
  'disputes.statusInMediation',
  'disputes.statusAwaitingResponse',
  'disputes.statusResolved',
  'disputes.statusEscalated',
  'disputes.statusWithdrawn',
  'disputes.statusClosed',
  // DisputeCard — disputePriorityKeys
  'disputes.priorityLow',
  'disputes.priorityMedium',
  'disputes.priorityHigh',
  'disputes.priorityUrgent',
  // DisputeCard — disputeCategoryKeys
  'disputes.categoryNoise',
  'disputes.categoryPropertyDamage',
  'disputes.categoryPayment',
  'disputes.categoryLeaseTerms',
  'disputes.categoryCommonArea',
  'disputes.categoryParking',
  'disputes.categoryPets',
  'disputes.categoryMaintenance',
  'disputes.categoryPrivacy',
  'disputes.categoryHarassment',
  'disputes.categoryOther',
  // ResolutionCard — static copy
  'disputes.resolution.approval',
  'disputes.resolution.proposedBy',
  'disputes.resolution.proposalHeading',
  'disputes.resolution.terms',
  'disputes.resolution.termAssignedTo',
  'disputes.resolution.termDue',
  'disputes.resolution.termCompleted',
  'disputes.resolution.votes',
  'disputes.resolution.voteAccepted',
  'disputes.resolution.voteRejected',
  'disputes.resolution.reject',
  'disputes.resolution.accept',
  'disputes.resolution.finalize',
  'disputes.resolution.markImplemented',
  // ResolutionCard — resolutionStatusKeys
  'disputes.resolution.status.proposed',
  'disputes.resolution.status.accepted',
  'disputes.resolution.status.rejected',
  'disputes.resolution.status.partiallyAccepted',
  'disputes.resolution.status.implemented',
  // ActionItemCard — static copy
  'disputes.action.assignedTo',
  'disputes.action.completedNotes',
  'disputes.action.reminderSentOn',
  'disputes.action.escalatedOn',
  'disputes.action.view',
  'disputes.action.start',
  'disputes.action.complete',
  'disputes.action.sendReminder',
  'disputes.action.escalate',
  'disputes.action.dueOn',
  'disputes.action.dueToday',
  'disputes.action.dueTomorrow',
  // ActionItemCard — actionStatusKeys
  'disputes.action.status.pending',
  'disputes.action.status.inProgress',
  'disputes.action.status.completed',
  'disputes.action.status.overdue',
  'disputes.action.status.escalated',
];

/** Count-driven keys resolved through react-i18next pluralization. */
const PLURAL_KEYS = [
  'disputes.partyCount',
  'disputes.action.dueInDays',
  'disputes.action.overdueBy',
];

/** Resolve the ppt-web `src/features/disputes/components` dir from cwd. */
function cardsDir(): string {
  let dir = process.cwd();
  for (let i = 0; i < 6; i++) {
    const candidate = resolve(dir, 'src/features/disputes/components');
    if (existsSync(candidate)) return candidate;
    const apps = resolve(dir, 'apps/ppt-web/src/features/disputes/components');
    if (existsSync(apps)) return apps;
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  throw new Error(`could not locate src/features/disputes/components from cwd ${process.cwd()}`);
}

const CARD_FILES = ['DisputeCard.tsx', 'ResolutionCard.tsx', 'ActionItemCard.tsx'];

/**
 * Distinctive English phrases from the en bundle. None of these may appear in
 * the card sources: their presence means the copy was re-inlined as a
 * hardcoded literal instead of being read from the message catalog.
 */
const FORBIDDEN_LITERALS = [
  'Filed by',
  'Assigned to',
  'Resolution Proposal',
  'Mark as Implemented',
  'Send Reminder',
  'Overdue by',
  'Due today',
  'Proposed by',
];

describe('dispute cards i18n', () => {
  it('covers exactly the six shipped locale bundles', () => {
    expect(Object.keys(BUNDLES).sort()).toEqual(['cs', 'de', 'en', 'hu', 'pl', 'sk']);
  });

  for (const [locale, bundle] of Object.entries(BUNDLES)) {
    describe(`locale: ${locale}`, () => {
      for (const path of REQUIRED_KEYS) {
        it(`defines a non-empty ${path}`, () => {
          expect(nonEmptyString(getPath(bundle, path)), `${path} missing in ${locale}.json`).toBe(
            true
          );
        });
      }

      for (const path of PLURAL_KEYS) {
        it(`defines plural variants for ${path}`, () => {
          // Every bundle has _one and _other; Slavic bundles add _few and _many.
          const required = SLAVIC.has(locale)
            ? ['_one', '_few', '_many', '_other']
            : ['_one', '_other'];
          for (const suffix of required) {
            expect(
              nonEmptyString(getPath(bundle, `${path}${suffix}`)),
              `${path}${suffix} missing in ${locale}.json`
            ).toBe(true);
          }
        });
      }
    });
  }

  describe('source guard: cards route copy through react-i18next', () => {
    const sources = Object.fromEntries(
      CARD_FILES.map((file) => [file, readFileSync(resolve(cardsDir(), file), 'utf8')])
    );

    for (const file of CARD_FILES) {
      it(`${file} reads translations via useTranslation / t(...)`, () => {
        const src = sources[file];
        expect(src.includes('useTranslation'), `${file} dropped useTranslation`).toBe(true);
        expect(src.includes('t('), `${file} no longer calls t(...)`).toBe(true);
      });

      for (const literal of FORBIDDEN_LITERALS) {
        it(`${file} contains no hardcoded "${literal}"`, () => {
          expect(
            sources[file].includes(literal),
            `${file} inlines the hardcoded English phrase "${literal}" — route it through t('disputes.*')`
          ).toBe(false);
        });
      }
    }
  });
});

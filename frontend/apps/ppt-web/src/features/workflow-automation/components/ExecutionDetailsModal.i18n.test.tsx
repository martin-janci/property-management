/// <reference types="vitest/globals" />
/**
 * ExecutionDetailsModal trigger-type label i18n regression
 * (code-review-ppt-web-ui-workflow-automation-i18n-gap).
 *
 * The execution-details modal renders the execution's trigger type in its
 * timing grid. That value was produced with `log.triggerType.replace('_', ' ')`
 * + a CSS `capitalize` class — i.e. an English-only, lowercased-enum string
 * ("time based", "event based") baked into the component, bypassing the
 * `automation.execution.{scheduled,event,manual,condition}` i18n keys that the
 * sibling `ExecutionLogItem` already uses for the very same `TriggerType`
 * field. A non-English manager saw the whole modal localized except this one
 * leaked English word (and, worse, `.replace('_', ' ')` replaces only the
 * FIRST underscore, so multi-word enum values were mangled too).
 *
 * The fix routes the label through the existing `automation.execution.*` keys,
 * matching `ExecutionLogItem`'s mapping exactly. This suite renders
 * `ExecutionDetailsModal` through a real per-locale i18next instance (same
 * six-bundle, `fallbackLng: 'en'` resolution the app uses at runtime) and
 * asserts — with hard, non-snapshot assertions — that the trigger label shows
 * each locale's own bundle string and never the old English
 * `replace('_', ' ')` literal.
 *
 * It fails on `main` (the modal renders "time based"/"event based" regardless
 * of locale) and passes once the label resolves through the shared keys.
 */

import type { ExecutionLog, TriggerType } from '@ppt/api-client';
import { render } from '@testing-library/react';
import i18next, { type i18n as I18nInstance } from 'i18next';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it } from 'vitest';
import cs from '../../../../messages/cs.json';
import de from '../../../../messages/de.json';
import en from '../../../../messages/en.json';
import hu from '../../../../messages/hu.json';
import pl from '../../../../messages/pl.json';
import sk from '../../../../messages/sk.json';
import { ExecutionDetailsModal } from './ExecutionDetailsModal';

/** Locales this suite exercises. */
const LOCALES = ['en', 'sk', 'cs', 'de'] as const;
type Locale = (typeof LOCALES)[number];

/**
 * A standalone i18next instance mirroring `src/i18n/index.ts` (six bundles,
 * `fallbackLng: 'en'`), so each render exercises the SAME resolution + fallback
 * path the component sees at runtime rather than the English-only test global.
 */
function makeI18n(lng: Locale): I18nInstance {
  const instance = i18next.createInstance();
  instance.init({
    resources: {
      en: { translation: en },
      sk: { translation: sk },
      cs: { translation: cs },
      de: { translation: de },
      pl: { translation: pl },
      hu: { translation: hu },
    },
    lng,
    fallbackLng: 'en',
    supportedLngs: ['en', 'sk', 'cs', 'de', 'pl', 'hu'],
    interpolation: { escapeValue: false },
  });
  return instance;
}

/** Localized `automation.execution.*` leaf for the given locale. */
const EXEC_STRINGS: Record<Locale, Record<string, string>> = {
  en: en.automation.execution as Record<string, string>,
  sk: sk.automation.execution as Record<string, string>,
  cs: cs.automation.execution as Record<string, string>,
  de: de.automation.execution as Record<string, string>,
};

/** TriggerType → the `automation.execution.*` leaf key its label resolves to. */
const TRIGGER_LABEL_LEAF: Record<TriggerType, string> = {
  time_based: 'scheduled',
  event_based: 'event',
  manual: 'manual',
  condition_based: 'condition',
};

function logWithTrigger(triggerType: TriggerType): ExecutionLog {
  return {
    id: 'exec-1',
    ruleId: 'rule-1',
    ruleName: 'My Rule',
    status: 'completed',
    triggerType,
    startedAt: '2027-01-01T09:00:00.000Z',
  };
}

function renderModal(lng: Locale, triggerType: TriggerType) {
  return render(
    <I18nextProvider i18n={makeI18n(lng)}>
      <ExecutionDetailsModal log={logWithTrigger(triggerType)} onClose={() => {}} />
    </I18nextProvider>
  );
}

/** The old English literals the `replace('_', ' ')` path produced. */
const ENGLISH_RAW_TRIGGERS = ['time based', 'event based', 'condition based'] as const;

describe('ExecutionDetailsModal trigger-type label — localized across locales', () => {
  it('shows each locale its own time_based trigger label', () => {
    for (const lng of LOCALES) {
      const { container, unmount } = renderModal(lng, 'time_based');
      expect(container.textContent).toContain(EXEC_STRINGS[lng][TRIGGER_LABEL_LEAF.time_based]);
      unmount();
    }
  });
});

describe('ExecutionDetailsModal trigger-type label — non-English regression guard', () => {
  // Hard assertions (not snapshots) so `vitest -u` cannot silently bless an
  // English-literal regression.
  const NON_ENGLISH = LOCALES.filter((l): l is Exclude<Locale, 'en'> => l !== 'en');
  const TRIGGERS: TriggerType[] = ['time_based', 'event_based', 'manual', 'condition_based'];

  for (const lng of NON_ENGLISH) {
    describe(`locale: ${lng}`, () => {
      for (const triggerType of TRIGGERS) {
        it(`renders the localized ${triggerType} label, never the English literal`, () => {
          const { container } = renderModal(lng, triggerType);
          expect(container.textContent).toContain(
            EXEC_STRINGS[lng][TRIGGER_LABEL_LEAF[triggerType]]
          );
          for (const raw of ENGLISH_RAW_TRIGGERS) {
            expect(container.textContent).not.toContain(raw);
          }
        });
      }
    });
  }
});

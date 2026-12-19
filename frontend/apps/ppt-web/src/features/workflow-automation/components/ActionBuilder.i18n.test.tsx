/// <reference types="vitest/globals" />
/**
 * ActionBuilder action-type sub-label i18n regression
 * (code-review-ppt-web-ui-workflow-builder-i18n).
 *
 * Each configured action in the rule builder renders a muted secondary label
 * under the action name showing the action's underlying type. That label was
 * produced with `action.type.replace(/_/g, ' ')` + a CSS `capitalize` class —
 * i.e. an English-only string ("send notification", "generate report") baked
 * into the component, bypassing the `automation.actionBuilder.typeXxx` i18n
 * keys that every other type reference already uses. A non-English manager saw
 * the whole builder localized except this one leaked English word.
 *
 * The fix routes the sub-label through the existing `typeXxx` keys via
 * `getActionTypeLabel`. This suite renders `ActionBuilder` through a real
 * per-locale i18next instance (same six-bundle, `fallbackLng: 'en'` resolution
 * the app uses at runtime) and asserts — with hard, non-snapshot assertions —
 * that the sub-label shows each locale's own bundle string and never the old
 * English `replace(/_/g, ' ')` literal.
 *
 * The action is given an explicit custom `name` so the localized type label can
 * only come from the sub-label under test, not from `action.name`: before the
 * fix the localized string is absent from a non-English render; after it, it is
 * present and the English literal is gone.
 */

import type { AutomationAction } from '@ppt/api-client';
import { render, within } from '@testing-library/react';
import i18next, { type i18n as I18nInstance } from 'i18next';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it } from 'vitest';
import cs from '../../../../messages/cs.json';
import de from '../../../../messages/de.json';
import en from '../../../../messages/en.json';
import hu from '../../../../messages/hu.json';
import pl from '../../../../messages/pl.json';
import sk from '../../../../messages/sk.json';
import { ActionBuilder } from './ActionBuilder';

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

/** Localized `automation.actionBuilder.*` leaf for the given locale. */
const ACTION_STRINGS: Record<Locale, Record<string, string>> = {
  en: en.automation.actionBuilder as Record<string, string>,
  sk: sk.automation.actionBuilder as Record<string, string>,
  cs: cs.automation.actionBuilder as Record<string, string>,
  de: de.automation.actionBuilder as Record<string, string>,
};

const CUSTOM_NAME = 'My Custom Step';

function notificationAction(): AutomationAction[] {
  return [{ type: 'send_notification', name: CUSTOM_NAME, config: {}, order: 0 }];
}

function reportAction(): AutomationAction[] {
  return [{ type: 'generate_report', name: CUSTOM_NAME, config: {}, order: 0 }];
}

function renderActions(lng: Locale, actions: AutomationAction[]) {
  return render(
    <I18nextProvider i18n={makeI18n(lng)}>
      <ActionBuilder actions={actions} onChange={() => {}} />
    </I18nextProvider>
  );
}

/** The old English literals the `replace(/_/g, ' ')` path produced. */
const ENGLISH_RAW_TYPES = ['send notification', 'generate report'] as const;

describe('ActionBuilder action-type sub-label — localized across locales', () => {
  it('shows each locale its own send_notification type label', () => {
    for (const lng of LOCALES) {
      const { getByRole, unmount } = renderActions(lng, notificationAction());
      // The configured action's custom name is its heading; the sub-label sits
      // in the same card.
      const heading = getByRole('heading', { name: CUSTOM_NAME });
      const card = heading.closest('div')?.parentElement as HTMLElement;
      expect(within(card).getByText(ACTION_STRINGS[lng].typeSendNotification)).toBeTruthy();
      unmount();
    }
  });
});

describe('ActionBuilder action-type sub-label — non-English regression guard', () => {
  // Hard assertions (not snapshots) so `vitest -u` cannot silently bless an
  // English-literal regression.
  const NON_ENGLISH = LOCALES.filter((l): l is Exclude<Locale, 'en'> => l !== 'en');

  for (const lng of NON_ENGLISH) {
    describe(`locale: ${lng}`, () => {
      it('renders the localized send_notification label, never the English literal', () => {
        const { container } = renderActions(lng, notificationAction());
        expect(container.textContent).toContain(ACTION_STRINGS[lng].typeSendNotification);
        for (const raw of ENGLISH_RAW_TYPES) {
          expect(container.textContent).not.toContain(raw);
        }
      });

      it('renders the localized generate_report label, never the English literal', () => {
        const { container } = renderActions(lng, reportAction());
        expect(container.textContent).toContain(ACTION_STRINGS[lng].typeGenerateReport);
        for (const raw of ENGLISH_RAW_TYPES) {
          expect(container.textContent).not.toContain(raw);
        }
      });
    });
  }
});

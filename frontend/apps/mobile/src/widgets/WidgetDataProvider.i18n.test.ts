/**
 * WidgetDataProvider — quick-action label & announcement-fallback i18n
 * regression test (code-review-mobile-rn-widgets-i18n-labels).
 *
 * `fetchQuickActionsData` returned its action labels ("Report Fault",
 * "Announcements", "Vote", "Documents") and `fetchAnnouncementData` returned
 * its empty-state title ("No announcements") as hardcoded English string
 * literals, even though the app is fully localized (sk/cs/de/pl/hu). This locks
 * the contract: every user-facing widget string is now sourced from an i18n key
 * under the `widgets.*` namespace, so it follows the language the user picked.
 *
 * `WidgetDataProvider` is a plain class (not a React component), so — mirroring
 * `src/i18n/format.ts` and `src/voice/VoiceCommands.ts` — it reads the shared
 * i18next singleton rather than the `useTranslation` hook. The test therefore
 * initialises that same singleton with the real locale bundles and asserts
 * against actual translated output.
 *
 * Two layers of assertion:
 *  1. Behaviour layer — the produced strings are locale-distinct (en vs sk) and
 *     the OLD hardcoded English literals never appear once a non-en language is
 *     active. If any string were still hardcoded, those assertions would fail.
 *  2. Resource layer — every locale JSON actually carries the `widgets.data.*`
 *     and `widgets.quickActions.*` keys with real values.
 */

import i18n from 'i18next';
import cs from '../locales/cs.json';
import de from '../locales/de.json';
import en from '../locales/en.json';
import hu from '../locales/hu.json';
import pl from '../locales/pl.json';
import sk from '../locales/sk.json';
import type { AnnouncementWidgetData, QuickActionsWidgetData } from './types';
import { WidgetDataProvider } from './WidgetDataProvider';

const LOCALES = { en, sk, cs, de, pl, hu } as const;

// Old hardcoded English literals that must no longer be produced once a
// non-en language is active.
const HARDCODED_EN_LABELS = ['Report Fault', 'Announcements', 'Vote', 'Documents'];
const HARDCODED_EN_NO_ANNOUNCEMENTS = 'No announcements';

function labelById(data: QuickActionsWidgetData, id: string): string {
  const action = data.actions.find((a) => a.id === id);
  if (!action) {
    throw new Error(`quick action ${id} missing`);
  }
  return action.label;
}

beforeAll(async () => {
  await i18n.init({
    lng: 'en',
    fallbackLng: 'en',
    resources: {
      en: { translation: en },
      sk: { translation: sk },
      cs: { translation: cs },
      de: { translation: de },
      pl: { translation: pl },
      hu: { translation: hu },
    },
    interpolation: { escapeValue: false },
  });
});

afterAll(async () => {
  await i18n.changeLanguage('en');
});

describe('WidgetDataProvider quick-action label i18n', () => {
  const provider = new WidgetDataProvider('https://example.test');

  it('produces the English labels from i18n when the language is en', async () => {
    await i18n.changeLanguage('en');
    const data = (await provider.fetchWidgetData({
      id: 'q',
      type: 'quick_actions',
      size: 'small',
      refreshInterval: 60,
    })) as QuickActionsWidgetData;
    expect(labelById(data, 'report-fault')).toBe('Report Fault');
    expect(labelById(data, 'view-announcements')).toBe('Announcements');
    expect(labelById(data, 'vote')).toBe('Vote');
    expect(labelById(data, 'documents')).toBe('Documents');
  });

  it('localizes quick-action labels for a non-en language', async () => {
    await i18n.changeLanguage('sk');
    const data = (await provider.fetchWidgetData({
      id: 'q',
      type: 'quick_actions',
      size: 'small',
      refreshInterval: 60,
    })) as QuickActionsWidgetData;

    expect(labelById(data, 'report-fault')).toBe(sk.widgets.quickActions.reportFault);
    expect(labelById(data, 'view-announcements')).toBe(sk.widgets.quickActions.announcements);
    expect(labelById(data, 'vote')).toBe(sk.widgets.quickActions.vote);
    expect(labelById(data, 'documents')).toBe(sk.widgets.quickActions.documents);

    // Locale-distinct: Slovak differs from the English literals.
    expect(labelById(data, 'report-fault')).not.toBe(en.widgets.quickActions.reportFault);
    // And none of the old hardcoded English literals leak through.
    for (const action of data.actions) {
      expect(HARDCODED_EN_LABELS).not.toContain(action.label);
    }
  });
});

describe('WidgetDataProvider announcement empty-state i18n', () => {
  const provider = new WidgetDataProvider('https://example.test');
  let originalFetch: typeof globalThis.fetch;

  beforeEach(() => {
    originalFetch = globalThis.fetch;
    globalThis.fetch = jest.fn(async () => ({
      ok: true,
      status: 200,
      json: async () => ({ announcements: [] }),
    })) as unknown as typeof fetch;
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
  });

  it('uses the localized empty-state title when there is no announcement', async () => {
    await i18n.changeLanguage('sk');
    const data = (await provider.fetchWidgetData({
      id: 'a',
      type: 'latest_announcement',
      size: 'medium',
      refreshInterval: 30,
    })) as AnnouncementWidgetData;

    expect(data.title).toBe(sk.widgets.data.noAnnouncements);
    expect(data.title).not.toBe(HARDCODED_EN_NO_ANNOUNCEMENTS);
    expect(data.title).not.toBe(en.widgets.data.noAnnouncements);
  });
});

describe('widgets.* resource coverage', () => {
  const quickActionKeys = ['reportFault', 'announcements', 'vote', 'documents'] as const;

  it.each(Object.keys(LOCALES))(
    'locale %s carries every widget quick-action / data key',
    (lang) => {
      const bundle = LOCALES[lang as keyof typeof LOCALES] as {
        widgets?: {
          data?: Record<string, string>;
          quickActions?: Record<string, string>;
        };
      };
      expect(bundle.widgets?.quickActions).toBeDefined();
      for (const key of quickActionKeys) {
        expect(typeof bundle.widgets?.quickActions?.[key]).toBe('string');
        expect(bundle.widgets?.quickActions?.[key]).toBeTruthy();
      }
      expect(typeof bundle.widgets?.data?.noAnnouncements).toBe('string');
      expect(bundle.widgets?.data?.noAnnouncements).toBeTruthy();
    }
  );

  it('translations are locale-distinct for a representative key', () => {
    const values = Object.values(LOCALES).map((b) => b.widgets.quickActions.reportFault);
    expect(new Set(values).size).toBe(values.length);
  });
});

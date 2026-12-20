/// <reference types="vitest/globals" />
/**
 * `WelcomeModal` i18n regression (code-review-ppt-web-ui-dialog-i18n-gap).
 *
 * The onboarding welcome dialog rendered two hardcoded English SVG `<title>`
 * accessible labels — "Close" on the dismiss button and "Welcome" on the
 * hero icon — instead of `t()`. SVG `<title>` supplies the accessible name a
 * screen reader announces, so sk/cs/de/pl/hu users heard English on the very
 * first screen they meet. The close label was pointed at the shared
 * `aria.close` key and the hero icon at a new `onboarding.welcomeIconLabel`
 * key, both rendered via `useTranslation`.
 *
 * Hardcoded UI copy is invisible to typecheck + lint — it only surfaces when
 * the app runs in a non-English locale. This test locks the fix in two ways:
 *   1. render-level — `WelcomeModal` is rendered under a non-English locale
 *      and must announce the *translated* titles (a hardcoded "Close" /
 *      "Welcome" fails here);
 *   2. bundle-level — every key the component reads must exist, and be a
 *      non-empty string, in all six shipped locale bundles (a missing key
 *      would silently fall back to English via `fallbackLng`).
 */
import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import { WelcomeModal } from '../features/onboarding/components/WelcomeModal';

type Json = Record<string, unknown>;

const BUNDLES: Record<string, Json> = { en, sk, cs, de, pl, hu };

/** Keys the WelcomeModal component renders through `t()` for its SVG titles. */
const COMPONENT_KEYS = ['aria.close', 'onboarding.welcomeIconLabel'] as const;

function getPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, part) => {
    if (acc === null || typeof acc !== 'object') return undefined;
    return (acc as Json)[part];
  }, obj);
}

/** Register a locale's bundle with the test i18n instance (setup only loads en). */
function useLocale(locale: string) {
  i18n.addResourceBundle(locale, 'translation', BUNDLES[locale], true, true);
  return i18n.changeLanguage(locale);
}

afterEach(async () => {
  await i18n.changeLanguage('en');
});

describe('WelcomeModal i18n', () => {
  it('renders the close button accessible name from the active locale, not hardcoded English', async () => {
    await useLocale('sk');
    render(
      <WelcomeModal
        isOpen
        tours={[]}
        onStartTour={() => {}}
        onSkipAll={() => {}}
        onClose={() => {}}
      />
    );

    expect(screen.getByRole('button', { name: 'Zavrieť' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Close' })).not.toBeInTheDocument();
  });

  it('renders the welcome hero icon title from the active locale, not hardcoded English', async () => {
    await useLocale('de');
    render(
      <WelcomeModal
        isOpen
        tours={[]}
        onStartTour={() => {}}
        onSkipAll={() => {}}
        onClose={() => {}}
      />
    );

    expect(screen.getByTitle('Willkommen')).toBeInTheDocument();
    expect(screen.queryByTitle('Welcome')).not.toBeInTheDocument();
  });

  it('covers exactly the six shipped locale bundles', () => {
    expect(Object.keys(BUNDLES).sort()).toEqual(['cs', 'de', 'en', 'hu', 'pl', 'sk']);
  });

  for (const [locale, bundle] of Object.entries(BUNDLES)) {
    for (const key of COMPONENT_KEYS) {
      it(`defines a non-empty ${key} in ${locale}.json`, () => {
        const value = getPath(bundle, key);
        expect(value, `${key} missing in ${locale}.json`).toBeTypeOf('string');
        expect((value as string).trim().length).toBeGreaterThan(0);
      });
    }
  }
});

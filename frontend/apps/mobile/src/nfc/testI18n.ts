/**
 * Shared i18next bootstrap for NFC controller test suites.
 *
 * `NFCAccessController` localizes its user-facing access-result and
 * hardware-state copy through the shared i18next singleton (see the `t()`
 * helper in `NFCAccessController.ts`), mirroring `../i18n/format.ts` and
 * `../voice/VoiceCommands.ts`. The app normally initialises that singleton in
 * `../i18n`, but jest mocks `../i18n` away (see `src/test/setup.ts`), so suites
 * that assert the controller's rendered strings must initialise the real
 * singleton themselves with the production locale bundles. Keeping that
 * bootstrap in one place avoids drift across the controller test suites.
 *
 * NOTE: this file is intentionally NOT a `*.test.ts` so jest does not pick it
 * up as a suite — it is imported by the suites that need it.
 */
import i18n from 'i18next';
import cs from '../locales/cs.json';
import de from '../locales/de.json';
import en from '../locales/en.json';
import hu from '../locales/hu.json';
import pl from '../locales/pl.json';
import sk from '../locales/sk.json';

/**
 * Initialise the shared i18next singleton with the real locale bundles and
 * select English. Idempotent: a second call just resets the active language to
 * `en` so suites can share one worker-global instance safely.
 */
export async function initNfcTestI18n(): Promise<void> {
  if (i18n.isInitialized) {
    await i18n.changeLanguage('en');
    return;
  }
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
}

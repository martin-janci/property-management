/**
 * NFCAccessController — user-facing-copy i18n regression test
 * (code-review-mobile-rn-nfc-wallet-hardcoded-i18n).
 *
 * `NFCAccessController` returned its user-facing strings as hardcoded English
 * literals even though the app is fully localized (sk/cs/de/pl/hu):
 *   - `getStateDescription()` — the hardware-state copy ("NFC is disabled.
 *     Enable it in Settings", "Ready for building access", …),
 *   - the `AccessAttemptResult.message` shown on a tap ("Access granted: …",
 *     "Credential has expired", "Access point not authorized", …), and
 *   - the Apple Wallet pass `description` ("<Building> Access").
 *
 * This locks the contract: every such string is now sourced from an i18n key
 * under the `nfc.*` namespace, so it follows the language the user picked.
 *
 * The controller is a plain class (not a React component), so — mirroring
 * `src/i18n/format.ts` and `src/voice/VoiceCommands.ts` — it reads the shared
 * i18next singleton rather than the `useTranslation` hook. The suite therefore
 * initialises that same singleton with the real locale bundles (via the shared
 * `initNfcTestI18n` helper) and asserts against actual translated output.
 *
 * Two layers of assertion:
 *  1. Behaviour — the rendered string is locale-distinct (en vs sk) and the OLD
 *     hardcoded English literals never appear once a non-en language is active.
 *  2. Resource — every locale JSON carries the `nfc.*` keys with locale-distinct
 *     values, proving the keys resolve to real translations.
 */

import i18n from 'i18next';
import cs from '../locales/cs.json';
import de from '../locales/de.json';
import en from '../locales/en.json';
import hu from '../locales/hu.json';
import pl from '../locales/pl.json';
import sk from '../locales/sk.json';
import { NFCAccessController } from './NFCAccessController';
import { initNfcTestI18n } from './testI18n';
import type { AccessAttemptResult, NFCCredential, NFCHardwareState } from './types';

const LOCALES = { en, sk, cs, de, pl, hu } as const;

// Old hardcoded English literals that must no longer be produced for a non-en
// language.
const HARDCODED_EN = [
  'NFC is not supported on this device',
  'NFC is disabled. Enable it in Settings',
  'Ready for building access',
  'NFC error. Please try again',
  'Credential has expired',
  'Access point not authorized',
  'Access not allowed at this time',
];

function controllerInState(state: NFCHardwareState): NFCAccessController {
  const controller = new NFCAccessController('http://localhost:8080');
  (controller as unknown as { state: NFCHardwareState }).state = state;
  return controller;
}

/** Reach the private, side-effect-free decision core. */
function validateAccess(
  controller: NFCAccessController,
  credential: NFCCredential,
  accessPointId: string
): AccessAttemptResult {
  return (
    controller as unknown as {
      validateAccess(c: NFCCredential, apId: string): AccessAttemptResult;
    }
  ).validateAccess(credential, accessPointId);
}

function makeCredential(overrides: Partial<NFCCredential> = {}): NFCCredential {
  return {
    id: 'cred-1',
    buildingId: 'bld-1',
    buildingName: 'Building 1',
    userId: 'user-1',
    accessLevel: 'resident',
    accessPoints: [{ id: 'ap-1', name: 'Main Entrance', type: 'main_entrance' }],
    validFrom: '2020-01-01T00:00:00.000Z',
    validUntil: '2999-01-01T00:00:00.000Z',
    status: 'active',
    usageCount: 0,
    encryptedData: 'enc',
    ...overrides,
  };
}

beforeAll(async () => {
  await initNfcTestI18n();
});

afterAll(async () => {
  await i18n.changeLanguage('en');
});

describe('NFCAccessController.getStateDescription i18n', () => {
  it('produces the English state copy when the language is en', async () => {
    await i18n.changeLanguage('en');
    expect(controllerInState('disabled').getStateDescription()).toBe(
      'NFC is disabled. Enable it in Settings'
    );
    expect(controllerInState('ready').getStateDescription()).toBe('Ready for building access');
  });

  it('localizes the state copy for a non-en language', async () => {
    await i18n.changeLanguage('sk');
    const skReady = controllerInState('ready').getStateDescription();
    expect(skReady).toBe(sk.nfc.state.ready);
    expect(skReady).not.toBe(en.nfc.state.ready);
    expect(HARDCODED_EN).not.toContain(skReady);
  });
});

describe('NFCAccessController access-result i18n', () => {
  it('produces the English grant/expiry messages when the language is en', async () => {
    await i18n.changeLanguage('en');
    const controller = new NFCAccessController('http://localhost:8080');

    const granted = validateAccess(controller, makeCredential(), 'ap-1');
    expect(granted.granted).toBe(true);
    expect(granted.message).toBe('Access granted: Main Entrance');

    const expired = validateAccess(
      controller,
      makeCredential({ validUntil: '2000-01-01T00:00:00.000Z' }),
      'ap-1'
    );
    expect(expired.message).toBe('Credential has expired');
  });

  it('localizes the access-result message for a non-en language', async () => {
    await i18n.changeLanguage('de');
    const controller = new NFCAccessController('http://localhost:8080');

    const granted = validateAccess(controller, makeCredential(), 'ap-1');
    // Interpolated access-point name survives localization…
    expect(granted.message).toContain('Main Entrance');
    // …but the copy around it is the German translation, not the English one.
    expect(granted.message).toBe(de.nfc.access.granted.replace('{{name}}', 'Main Entrance'));
    expect(granted.message).not.toBe('Access granted: Main Entrance');

    const expired = validateAccess(
      controller,
      makeCredential({ validUntil: '2000-01-01T00:00:00.000Z' }),
      'ap-1'
    );
    expect(expired.message).toBe(de.nfc.access.credentialExpired);
    expect(HARDCODED_EN).not.toContain(expired.message);
  });
});

describe('nfc.* resource coverage', () => {
  const stateKeys = [
    'unsupported',
    'disabled',
    'ready',
    'reading',
    'transmitting',
    'error',
  ] as const;
  const accessKeys = [
    'noActiveCredential',
    'credentialNotFound',
    'transmitFailed',
    'transmitError',
    'credentialStatus',
    'credentialExpired',
    'accessPointNotAuthorized',
    'timeRestricted',
    'granted',
    'unknownAccessPoint',
  ] as const;

  it.each(Object.keys(LOCALES))('locale %s carries every nfc.* key', (lang) => {
    const bundle = LOCALES[lang as keyof typeof LOCALES] as {
      nfc?: {
        state?: Record<string, string>;
        access?: Record<string, string>;
        wallet?: Record<string, string>;
      };
    };
    expect(bundle.nfc).toBeDefined();
    for (const key of stateKeys) {
      expect(typeof bundle.nfc?.state?.[key]).toBe('string');
      expect(bundle.nfc?.state?.[key]).toBeTruthy();
    }
    for (const key of accessKeys) {
      expect(typeof bundle.nfc?.access?.[key]).toBe('string');
      expect(bundle.nfc?.access?.[key]).toBeTruthy();
    }
    expect(typeof bundle.nfc?.wallet?.passDescription).toBe('string');
    expect(bundle.nfc?.wallet?.passDescription).toBeTruthy();
  });

  it('interpolation placeholders are preserved across every locale', () => {
    for (const bundle of Object.values(LOCALES)) {
      expect(bundle.nfc.access.credentialStatus).toContain('{{status}}');
      expect(bundle.nfc.access.granted).toContain('{{name}}');
      expect(bundle.nfc.wallet.passDescription).toContain('{{building}}');
    }
  });

  it('translations are locale-distinct for a representative key', () => {
    const values = Object.values(LOCALES).map((b) => b.nfc.state.ready);
    expect(new Set(values).size).toBe(values.length);
  });
});

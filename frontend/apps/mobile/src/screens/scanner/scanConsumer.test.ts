/**
 * scanConsumer — unit tests.
 *
 * Regression guard for the code-review finding
 * (code-review-mobile-rn-qrscan-no-consumer-no-camera): the QR parsing
 * pipeline had no consumer, so a scanned value was parsed and then dropped.
 * `handleScannedValue` is that consumer; these tests pin that it dispatches
 * each QR kind to the right place, feeds back + persists on success, and does
 * NOT dispatch/persist an invalid code.
 *
 * `feedback` and `persist` are injected so the defaults (Vibration /
 * AsyncStorage) stay out of the unit under test.
 */
import type { ContactQRData } from '../../qrcode';
import { handleScannedValue } from './scanConsumer';

// The external-URL branch of the parser logs via `console.warn` under `__DEV__`
// (jest-expo sets it true). Silence it so the suite output stays clean while
// still exercising that path — mirrors QRCodeScanner.test.ts.
let warnSpy: jest.SpyInstance;
beforeEach(() => {
  warnSpy = jest.spyOn(console, 'warn').mockImplementation(() => undefined);
});
afterEach(() => {
  warnSpy.mockRestore();
});

function makeDeps() {
  return {
    onNavigate: jest.fn(),
    openExternalUrl: jest.fn().mockResolvedValue(undefined),
    onSaveContact: jest.fn(),
    onBuildingAccess: jest.fn(),
    feedback: jest.fn(),
    persist: jest.fn().mockResolvedValue(undefined),
  };
}

describe('handleScannedValue — navigation dispatch', () => {
  it('routes a ppt:// deep link to the resolved in-app detail screen', async () => {
    const deps = makeDeps();
    const outcome = await handleScannedValue('ppt://faults/123', deps);

    expect(outcome.status).toBe('navigated');
    expect(outcome.target).toEqual({ screen: 'FaultDetail', params: { faultId: '123' } });
    expect(deps.onNavigate).toHaveBeenCalledWith('FaultDetail', { faultId: '123' });
    // success path: positive feedback + persisted to history
    expect(deps.feedback).toHaveBeenCalledWith(true);
    expect(deps.persist).toHaveBeenCalledTimes(1);
  });

  it('routes a document JSON payload to the Documents screen', async () => {
    const deps = makeDeps();
    const payload = JSON.stringify({
      ppt: true,
      type: 'document',
      documentId: 'doc-7',
      documentType: 'pdf',
    });

    const outcome = await handleScannedValue(payload, deps);

    expect(outcome.status).toBe('navigated');
    expect(deps.onNavigate).toHaveBeenCalledWith('Documents', { documentId: 'doc-7' });
  });
});

describe('handleScannedValue — non-navigation dispatch', () => {
  it('hands an external URL to openExternalUrl (never auto-opens)', async () => {
    const deps = makeDeps();
    const outcome = await handleScannedValue('https://example.com/page', deps);

    expect(outcome.status).toBe('opened_url');
    expect(deps.openExternalUrl).toHaveBeenCalledWith('https://example.com/page');
    expect(deps.onNavigate).not.toHaveBeenCalled();
  });

  it('hands a vCard to onSaveContact', async () => {
    const deps = makeDeps();
    const vcard = 'BEGIN:VCARD\nFN:Jane Doe\nTEL:+421900000000\nEND:VCARD';

    const outcome = await handleScannedValue(vcard, deps);

    expect(outcome.status).toBe('saved_contact');
    expect(deps.onSaveContact).toHaveBeenCalledTimes(1);
    const contact = deps.onSaveContact.mock.calls[0][0] as ContactQRData;
    expect(contact.name).toBe('Jane Doe');
  });

  it('hands a building_access payload to onBuildingAccess', async () => {
    const deps = makeDeps();
    const payload = JSON.stringify({
      ppt: true,
      type: 'building_access',
      buildingId: 'b1',
      accessPoint: 'Main gate',
      accessLevel: 'guest',
    });

    const outcome = await handleScannedValue(payload, deps);

    expect(outcome.status).toBe('building_access');
    expect(deps.onBuildingAccess).toHaveBeenCalledTimes(1);
    // success path: positive feedback + persisted to history
    expect(deps.feedback).toHaveBeenCalledWith(true);
    expect(deps.persist).toHaveBeenCalledTimes(1);
  });
});

describe('handleScannedValue — optional consumer dep absent (gh-issue-4033)', () => {
  // Regression guard: when the screen does not wire the optional `onSaveContact`
  // / `onBuildingAccess` consumer, the payload must be reported as `unhandled`
  // (routed to the screen's "unrecognized code" alert) — NOT as a silent
  // success. A missing consumer must not fire the positive haptic or write a
  // history entry.
  it('reports a vCard as unhandled when onSaveContact is not wired', async () => {
    const feedback = jest.fn();
    const persist = jest.fn().mockResolvedValue(undefined);
    const deps = {
      onNavigate: jest.fn(),
      openExternalUrl: jest.fn().mockResolvedValue(undefined),
      // onSaveContact intentionally omitted
      onBuildingAccess: jest.fn(),
      feedback,
      persist,
    };
    const vcard = 'BEGIN:VCARD\nFN:Jane Doe\nTEL:+421900000000\nEND:VCARD';

    const outcome = await handleScannedValue(vcard, deps);

    expect(outcome.status).toBe('unhandled');
    expect(feedback).not.toHaveBeenCalledWith(true);
    expect(persist).not.toHaveBeenCalled();
  });

  it('reports a building_access payload as unhandled when onBuildingAccess is not wired', async () => {
    const feedback = jest.fn();
    const persist = jest.fn().mockResolvedValue(undefined);
    const deps = {
      onNavigate: jest.fn(),
      openExternalUrl: jest.fn().mockResolvedValue(undefined),
      onSaveContact: jest.fn(),
      // onBuildingAccess intentionally omitted
      feedback,
      persist,
    };
    const payload = JSON.stringify({
      ppt: true,
      type: 'building_access',
      buildingId: 'b1',
      accessPoint: 'Main gate',
      accessLevel: 'resident',
    });

    const outcome = await handleScannedValue(payload, deps);

    expect(outcome.status).toBe('unhandled');
    expect(feedback).not.toHaveBeenCalledWith(true);
    expect(persist).not.toHaveBeenCalled();
  });
});

describe('handleScannedValue — invalid input', () => {
  it('buzzes failure and does not dispatch or persist an unrecognized code', async () => {
    const deps = makeDeps();
    const outcome = await handleScannedValue('   not a known qr payload   ', deps);

    expect(outcome.status).toBe('invalid');
    expect(deps.feedback).toHaveBeenCalledWith(false);
    expect(deps.persist).not.toHaveBeenCalled();
    expect(deps.onNavigate).not.toHaveBeenCalled();
    expect(deps.openExternalUrl).not.toHaveBeenCalled();
  });
});

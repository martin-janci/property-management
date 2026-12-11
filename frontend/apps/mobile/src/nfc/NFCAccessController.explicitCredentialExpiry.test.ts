/**
 * Regression guard for `code-review-mobile-rn-nfc-explicit-id-no-expiry`.
 *
 * `startAccessSession(credentialId)` used to resolve an explicitly-passed
 * credential via `NFCCredentialManager.getCredentialById()`, which matches on
 * id ALONE — it never checks `status` or `validUntil`. The auto-select branch
 * (no id passed) instead goes through `getActiveCredentials()`, which keeps
 * only `status === 'active'` credentials whose validity window is still open.
 *
 * The result was a defense-in-depth gap: a caller could start an access
 * session — and proceed to transmit over NFC — with an expired or revoked
 * credential simply by naming its id, even though the auto-select path would
 * have rejected the very same credential. These tests pin that an explicitly-
 * named expired/suspended/revoked credential is now rejected with the same
 * `No active credential found` error the auto-select path raises, while an
 * explicitly-named active credential still starts the session.
 *
 * The session rejection happens before any native hardware call, so these
 * tests run with the native `PPTNFC` module ABSENT (the jest default) and
 * drive the controller straight to the `ready` state. Real credential-manager
 * methods are exercised (credentials are seeded directly into its cache) so the
 * active/expired decision is the production one, not a mock.
 */
import { Vibration } from 'react-native';

import { NFCAccessController } from './NFCAccessController';
import type { NFCCredentialManager } from './NFCCredentialManager';
import type { CredentialStatus, NFCCredential, NFCHardwareState } from './types';

const API_BASE_URL = 'http://localhost:8080';

function makeCredential(overrides: Partial<NFCCredential> = {}): NFCCredential {
  return {
    id: 'cred-1',
    buildingId: 'building-1',
    buildingName: 'Building 1',
    userId: 'user-1',
    accessLevel: 'resident',
    accessPoints: [{ id: 'ap-1', name: 'Main Entrance', type: 'main_entrance' }],
    validFrom: '2020-01-01T00:00:00.000Z',
    validUntil: '2999-01-01T00:00:00.000Z',
    status: 'active',
    usageCount: 0,
    encryptedData: 'ZW5jcnlwdGVk',
    ...overrides,
  };
}

/** Seed the private credential cache so real manager resolution logic runs. */
function seedCredentials(manager: NFCCredentialManager, creds: NFCCredential[]): void {
  (manager as unknown as { credentials: NFCCredential[] }).credentials = creds;
}

/** Force the controller into the `ready` state without a native hardware probe. */
function forceReady(controller: NFCAccessController): void {
  (controller as unknown as { state: NFCHardwareState }).state = 'ready';
}

function activeCredentialIdOf(controller: NFCAccessController): string | null {
  return (controller as unknown as { activeCredentialId: string | null }).activeCredentialId;
}

beforeEach(() => {
  jest.spyOn(Vibration, 'vibrate').mockImplementation(() => {});
});

afterEach(() => {
  jest.restoreAllMocks();
});

describe('NFCAccessController.startAccessSession — explicit credential id is re-validated', () => {
  it.each<[CredentialStatus, string]>([
    ['expired', 'an expired'],
    ['revoked', 'a revoked'],
    ['suspended', 'a suspended'],
  ])('rejects %s credential named explicitly by id', async (status) => {
    const controller = new NFCAccessController(API_BASE_URL);
    forceReady(controller);
    seedCredentials(controller.getCredentialManager(), [makeCredential({ id: 'cred-x', status })]);

    await expect(controller.startAccessSession('cred-x')).rejects.toThrow(
      'No active credential found'
    );
    // No session was armed for the rejected credential.
    expect(activeCredentialIdOf(controller)).toBeNull();
    expect(controller.getState()).toBe('ready');
  });

  it('rejects an active-but-past-validUntil credential named explicitly by id', async () => {
    const controller = new NFCAccessController(API_BASE_URL);
    forceReady(controller);
    seedCredentials(controller.getCredentialManager(), [
      makeCredential({ id: 'cred-x', status: 'active', validUntil: '2000-01-01T00:00:00.000Z' }),
    ]);

    await expect(controller.startAccessSession('cred-x')).rejects.toThrow(
      'No active credential found'
    );
    expect(activeCredentialIdOf(controller)).toBeNull();
  });

  it('rejects an active-but-future-validFrom credential named explicitly by id', async () => {
    const controller = new NFCAccessController(API_BASE_URL);
    forceReady(controller);
    // Validity window has not started yet (e.g. a lease that begins next month,
    // pre-issued for convenience). The lower bound must be enforced just like
    // the upper bound — mirror of the past-validUntil case above.
    seedCredentials(controller.getCredentialManager(), [
      makeCredential({ id: 'cred-x', status: 'active', validFrom: '2999-01-01T00:00:00.000Z' }),
    ]);

    await expect(controller.startAccessSession('cred-x')).rejects.toThrow(
      'No active credential found'
    );
    expect(activeCredentialIdOf(controller)).toBeNull();
  });

  it('still starts a session for an explicitly named active, in-window credential', async () => {
    const controller = new NFCAccessController(API_BASE_URL);
    forceReady(controller);
    seedCredentials(controller.getCredentialManager(), [makeCredential({ id: 'cred-ok' })]);

    await controller.startAccessSession('cred-ok');

    expect(activeCredentialIdOf(controller)).toBe('cred-ok');
    expect(controller.getState()).toBe('reading');
  });

  it('getActiveCredentialById mirrors the getActiveCredentials bar', () => {
    const manager = new NFCAccessController(API_BASE_URL).getCredentialManager();
    seedCredentials(manager, [
      makeCredential({ id: 'active' }),
      makeCredential({ id: 'revoked', status: 'revoked' }),
      makeCredential({ id: 'stale', validUntil: '2000-01-01T00:00:00.000Z' }),
      makeCredential({ id: 'not-yet', validFrom: '2999-01-01T00:00:00.000Z' }),
    ]);

    expect(manager.getActiveCredentialById('active')?.id).toBe('active');
    expect(manager.getActiveCredentialById('revoked')).toBeUndefined();
    expect(manager.getActiveCredentialById('stale')).toBeUndefined();
    expect(manager.getActiveCredentialById('not-yet')).toBeUndefined();
    expect(manager.getActiveCredentialById('missing')).toBeUndefined();
    // Consistency with the list-based selector the auto-path uses.
    expect(manager.getActiveCredentials().map((c) => c.id)).toEqual(['active']);
  });
});

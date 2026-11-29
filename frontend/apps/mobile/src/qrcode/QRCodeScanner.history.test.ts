/**
 * Code-review finding (QR scan history, JSON.parse): `getScanHistory` read the
 * persisted `@ppt/qr_scan_history` AsyncStorage blob with an unguarded
 * `JSON.parse(stored)`. A corrupt or partially-written blob (device killed
 * mid-write, external mutation, schema change) made the parse throw, which
 * rejected the promise and broke EVERY caller — `saveScanToHistory` (reads
 * history before unshifting), `getRecentScansCount`, and the history screen —
 * leaving the QR feature permanently wedged until storage was cleared.
 *
 * These tests pin the defensive contract: a corrupt or non-array stored value
 * degrades to an empty history instead of throwing, while well-formed data is
 * returned unchanged. The corrupt-blob case fails against the pre-fix code
 * (unguarded parse throws) — it is the IG3 regression proof.
 */
import AsyncStorage from '@react-native-async-storage/async-storage';
import { getScanHistory } from './QRCodeScanner';

jest.mock('@react-native-async-storage/async-storage', () => {
  const store = new Map<string, string>();
  return {
    __store: store,
    getItem: jest.fn(async (k: string) => store.get(k) ?? null),
    setItem: jest.fn(async (k: string, v: string) => {
      store.set(k, v);
    }),
    removeItem: jest.fn(async (k: string) => {
      store.delete(k);
    }),
  };
});

const SCAN_HISTORY_KEY = '@ppt/qr_scan_history';
const mockStore = (AsyncStorage as unknown as { __store: Map<string, string> }).__store;

describe('getScanHistory — defensive JSON parsing', () => {
  let warnSpy: jest.SpyInstance;
  beforeEach(() => {
    jest.clearAllMocks();
    mockStore.clear();
    warnSpy = jest.spyOn(console, 'warn').mockImplementation(() => undefined);
  });
  afterEach(() => {
    warnSpy.mockRestore();
  });

  it('returns an empty history when nothing is stored', async () => {
    await expect(getScanHistory()).resolves.toEqual([]);
  });

  it('returns the stored entries unchanged for a well-formed array blob', async () => {
    const entries = [
      {
        id: 'scan-1',
        qrCode: {
          type: 'unknown',
          raw: 'x',
          data: { type: 'unknown', content: 'x' },
          isValid: false,
        },
        scannedAt: '2026-01-01T00:00:00.000Z',
        action: 'unknown',
      },
    ];
    mockStore.set(SCAN_HISTORY_KEY, JSON.stringify(entries));
    await expect(getScanHistory()).resolves.toEqual(entries);
  });

  it('falls back to an empty history when the stored blob is corrupt JSON (does not throw)', async () => {
    // Simulate a partially-written / externally-corrupted AsyncStorage value.
    mockStore.set(SCAN_HISTORY_KEY, '{ broken json');
    // Pre-fix: `JSON.parse(stored)` throws and the promise rejects.
    await expect(getScanHistory()).resolves.toEqual([]);
  });

  it('falls back to an empty history when the stored blob is valid JSON but not an array', async () => {
    mockStore.set(SCAN_HISTORY_KEY, JSON.stringify({ not: 'an array' }));
    await expect(getScanHistory()).resolves.toEqual([]);
  });
});

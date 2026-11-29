/**
 * Regression guard: corrupt / legacy AsyncStorage payloads must not crash the
 * feedback store.
 *
 * `FeedbackManager.getDrafts()` and the private `getPendingFeedback()` (reached
 * through `getPendingFeedbackCount()` / `retryPendingFeedback()`) read JSON out
 * of AsyncStorage. A truncated write, a schema change, or hand-edited debug
 * data can leave a non-JSON string under `@ppt/feedback_drafts` /
 * `@ppt/pending_feedback`. An unguarded `JSON.parse` there throws a
 * `SyntaxError` that propagates up through every caller — saving a draft,
 * counting pending items, retrying submissions — effectively bricking the
 * feature until the app's storage is cleared.
 *
 * These tests assert the reads degrade to a sane empty default instead of
 * throwing. They fail before the try/catch guard is added (IG3).
 *
 * The suites below extend coverage to the module's core behaviours that were
 * previously untested — feedback creation (device-info opt-in/opt-out), the
 * submit success/queue-on-failure result paths, draft CRUD, the pending-retry
 * flush/keep-failed logic, and the metadata/diagnostics helpers. They assert
 * the manager's ACTUAL current behaviour (no refactor) against the globally
 * auto-mocked AsyncStorage (src/test/setup.ts) and a per-suite `fetch` stub.
 */
import AsyncStorage from '@react-native-async-storage/async-storage';

import { FeedbackManager } from './FeedbackManager';
import type { FeedbackSubmission } from './types';

const FEEDBACK_DRAFTS_KEY = '@ppt/feedback_drafts';
const PENDING_FEEDBACK_KEY = '@ppt/pending_feedback';

const getItem = jest.mocked(AsyncStorage.getItem);
const setItem = jest.mocked(AsyncStorage.setItem);
const removeItem = jest.mocked(AsyncStorage.removeItem);

function makeManager(): FeedbackManager {
  return new FeedbackManager('https://api.test.local', '1.0.0', '100');
}

beforeEach(() => {
  getItem.mockReset();
  setItem.mockReset();
  removeItem.mockReset();
  setItem.mockResolvedValue(undefined);
  removeItem.mockResolvedValue(undefined);
});

describe('FeedbackManager corrupt-storage resilience', () => {
  it('getDrafts returns [] when the stored drafts blob is not valid JSON', async () => {
    getItem.mockResolvedValue('{not json at all');

    const manager = makeManager();
    await expect(manager.getDrafts()).resolves.toEqual([]);
  });

  it('getPendingFeedbackCount returns 0 when the pending blob is corrupt', async () => {
    getItem.mockImplementation(async (key: string) =>
      key === PENDING_FEEDBACK_KEY ? '}{ broken' : null
    );

    const manager = makeManager();
    await expect(manager.getPendingFeedbackCount()).resolves.toBe(0);
  });

  it('saveDraft recovers from a corrupt existing draft list and persists a fresh one', async () => {
    getItem.mockResolvedValue('<<legacy binary>>');

    const manager = makeManager();
    await expect(
      manager.saveDraft({ type: 'bug', title: 'T', description: 'D' })
    ).resolves.toBeUndefined();

    // The write still happens, against a recovered empty base list.
    expect(setItem).toHaveBeenCalledWith(FEEDBACK_DRAFTS_KEY, expect.any(String));
    const written = JSON.parse(setItem.mock.calls[0][1]);
    expect(Array.isArray(written)).toBe(true);
    expect(written).toHaveLength(1);
    expect(written[0]).toMatchObject({ type: 'bug', title: 'T' });
  });

  it('still parses well-formed stored drafts', async () => {
    getItem.mockResolvedValue(JSON.stringify([{ title: 'kept', savedAt: 'x' }]));

    const manager = makeManager();
    await expect(manager.getDrafts()).resolves.toEqual([{ title: 'kept', savedAt: 'x' }]);
  });
});

describe('FeedbackManager auth-token header', () => {
  const fetchMock = jest.fn();

  beforeEach(() => {
    fetchMock.mockReset();
    fetchMock.mockResolvedValue({
      ok: true,
      json: async () => ({ id: 'fb-1' }),
    } as Response);
    globalThis.fetch = fetchMock as unknown as typeof fetch;
  });

  function headersOf(call: unknown): Record<string, string> {
    const init = (call as [string, { headers?: Record<string, string> }])[1];
    return init?.headers ?? {};
  }

  it('omits the Authorization header until a token is set', async () => {
    const manager = makeManager();

    await manager.submitFeedback({ type: 'bug', title: 'T', description: 'D' });

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0][0]).toBe('https://api.test.local/api/v1/feedback');
    expect(headersOf(fetchMock.mock.calls[0]).Authorization).toBeUndefined();
  });

  it('sends Bearer <token> once setAuthToken is called', async () => {
    const manager = makeManager();
    manager.setAuthToken('xyz');

    await manager.submitFeedback({ type: 'bug', title: 'T', description: 'D' });

    expect(headersOf(fetchMock.mock.calls[0]).Authorization).toBe('Bearer xyz');
  });

  it('drops the Authorization header again when the token is cleared', async () => {
    const manager = makeManager();
    manager.setAuthToken('xyz');
    manager.setAuthToken(null);

    await manager.submitFeedback({ type: 'bug', title: 'T', description: 'D' });

    expect(headersOf(fetchMock.mock.calls[0]).Authorization).toBeUndefined();
  });
});

describe('FeedbackManager.createFeedback', () => {
  it('attaches device info and app context by default (opted in)', () => {
    const manager = makeManager();
    manager.updateContext({ screen: 'Faults', userId: 'u-1', buildingId: 'b-9' });

    const feedback = manager.createFeedback(
      'feature',
      'Nice to have',
      'Please add dark mode',
      'me@example.com',
      'data:image/png;base64,AAAA'
    );

    expect(feedback).toMatchObject({
      type: 'feature',
      title: 'Nice to have',
      description: 'Please add dark mode',
      email: 'me@example.com',
      screenshot: 'data:image/png;base64,AAAA',
    });
    expect(feedback.deviceInfo).toBeDefined();
    expect(feedback.deviceInfo?.appVersion).toBe('1.0.0');
    expect(feedback.deviceInfo?.buildNumber).toBe('100');
    expect(feedback.appContext).toBeDefined();
    // Context set above must flow into the attached app context.
    expect(feedback.appContext?.currentScreen).toBe('Faults');
    expect(feedback.appContext?.userId).toBe('u-1');
    expect(feedback.appContext?.buildingId).toBe('b-9');
  });

  it('omits device info and app context when the user opts out', () => {
    const manager = makeManager();

    const feedback = manager.createFeedback(
      'bug',
      'Crash',
      'App crashes on open',
      undefined,
      undefined,
      false
    );

    expect(feedback.deviceInfo).toBeUndefined();
    expect(feedback.appContext).toBeUndefined();
    // The core report fields are still present regardless of the opt-out.
    expect(feedback).toMatchObject({
      type: 'bug',
      title: 'Crash',
      description: 'App crashes on open',
    });
  });
});

describe('FeedbackManager.submitFeedback result paths', () => {
  const fetchMock = jest.fn();

  beforeEach(() => {
    fetchMock.mockReset();
    globalThis.fetch = fetchMock as unknown as typeof fetch;
    getItem.mockResolvedValue(null);
  });

  it('returns success with the server id and does not queue the feedback on 2xx', async () => {
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ id: 'srv-42' }) } as Response);
    const manager = makeManager();

    const result = await manager.submitFeedback({ type: 'bug', title: 'T', description: 'D' });

    expect(result).toEqual({ success: true, id: 'srv-42' });
    // A successful submit must not write anything to the pending queue.
    expect(setItem).not.toHaveBeenCalledWith(PENDING_FEEDBACK_KEY, expect.anything());
  });

  it('POSTs a JSON body to the feedback endpoint', async () => {
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ id: 'srv-1' }) } as Response);
    const manager = makeManager();
    const feedback: FeedbackSubmission = { type: 'question', title: 'Q', description: 'How?' };

    await manager.submitFeedback(feedback);

    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('https://api.test.local/api/v1/feedback');
    expect(init.method).toBe('POST');
    expect(JSON.parse(init.body as string)).toMatchObject({
      type: 'question',
      title: 'Q',
      description: 'How?',
    });
  });

  it('queues the feedback and returns failure when the API rejects (non-2xx)', async () => {
    fetchMock.mockResolvedValue({ ok: false, status: 503, json: async () => ({}) } as Response);
    const errSpy = jest.spyOn(console, 'error').mockImplementation(() => {});
    const manager = makeManager();
    const feedback: FeedbackSubmission = { type: 'bug', title: 'Down', description: 'offline' };

    const result = await manager.submitFeedback(feedback);

    expect(result).toEqual({ success: false });
    // The failed submission is persisted to the pending queue for later retry.
    expect(setItem).toHaveBeenCalledWith(PENDING_FEEDBACK_KEY, JSON.stringify([feedback]));
    errSpy.mockRestore();
  });

  it('queues the feedback when fetch itself throws (network error)', async () => {
    fetchMock.mockRejectedValue(new Error('network down'));
    const errSpy = jest.spyOn(console, 'error').mockImplementation(() => {});
    const manager = makeManager();
    const feedback: FeedbackSubmission = { type: 'other', title: 'N', description: 'no net' };

    const result = await manager.submitFeedback(feedback);

    expect(result).toEqual({ success: false });
    expect(setItem).toHaveBeenCalledWith(PENDING_FEEDBACK_KEY, JSON.stringify([feedback]));
    errSpy.mockRestore();
  });
});

describe('FeedbackManager drafts CRUD', () => {
  it('saveDraft appends a timestamped draft onto the existing list', async () => {
    getItem.mockResolvedValue(JSON.stringify([{ title: 'first', savedAt: '2020-01-01' }]));
    const manager = makeManager();

    await manager.saveDraft({ type: 'bug', title: 'second', description: 'D' });

    const written = JSON.parse(setItem.mock.calls[0][1] as string);
    expect(written).toHaveLength(2);
    expect(written[0]).toMatchObject({ title: 'first' });
    expect(written[1]).toMatchObject({ type: 'bug', title: 'second' });
    expect(typeof written[1].savedAt).toBe('string');
  });

  it('deleteDraft removes the entry at the given index and persists the rest', async () => {
    getItem.mockResolvedValue(
      JSON.stringify([
        { title: 'a', savedAt: 'x' },
        { title: 'b', savedAt: 'y' },
        { title: 'c', savedAt: 'z' },
      ])
    );
    const manager = makeManager();

    await manager.deleteDraft(1);

    expect(setItem).toHaveBeenCalledWith(
      FEEDBACK_DRAFTS_KEY,
      JSON.stringify([
        { title: 'a', savedAt: 'x' },
        { title: 'c', savedAt: 'z' },
      ])
    );
  });

  it('clearDrafts removes the drafts storage key', async () => {
    const manager = makeManager();

    await manager.clearDrafts();

    expect(removeItem).toHaveBeenCalledWith(FEEDBACK_DRAFTS_KEY);
  });
});

describe('FeedbackManager.retryPendingFeedback', () => {
  const fetchMock = jest.fn();

  beforeEach(() => {
    fetchMock.mockReset();
    globalThis.fetch = fetchMock as unknown as typeof fetch;
  });

  it('re-posts every queued item and clears the queue when all succeed', async () => {
    const pending: FeedbackSubmission[] = [
      { type: 'bug', title: 'one', description: '1' },
      { type: 'feature', title: 'two', description: '2' },
    ];
    getItem.mockResolvedValue(JSON.stringify(pending));
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ id: 'ok' }) } as Response);
    const manager = makeManager();

    const count = await manager.retryPendingFeedback();

    expect(count).toBe(2);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    // Queue is rewritten to empty once everything flushed.
    expect(setItem).toHaveBeenCalledWith(PENDING_FEEDBACK_KEY, JSON.stringify([]));
  });

  it('keeps only the items that still fail and counts the ones that flushed', async () => {
    const first: FeedbackSubmission = { type: 'bug', title: 'ok', description: '1' };
    const second: FeedbackSubmission = { type: 'bug', title: 'stuck', description: '2' };
    getItem.mockResolvedValue(JSON.stringify([first, second]));
    fetchMock
      .mockResolvedValueOnce({ ok: true, json: async () => ({ id: 'ok' }) } as Response)
      .mockResolvedValueOnce({ ok: false, status: 500, json: async () => ({}) } as Response);
    const errSpy = jest.spyOn(console, 'error').mockImplementation(() => {});
    const manager = makeManager();

    const count = await manager.retryPendingFeedback();

    expect(count).toBe(1);
    // Only the still-failing item is written back to the queue.
    expect(setItem).toHaveBeenCalledWith(PENDING_FEEDBACK_KEY, JSON.stringify([second]));
    errSpy.mockRestore();
  });

  it('returns 0 and writes an empty queue when nothing is pending', async () => {
    getItem.mockResolvedValue(null);
    const manager = makeManager();

    const count = await manager.retryPendingFeedback();

    expect(count).toBe(0);
    expect(fetchMock).not.toHaveBeenCalled();
    expect(setItem).toHaveBeenCalledWith(PENDING_FEEDBACK_KEY, JSON.stringify([]));
  });
});

describe('FeedbackManager metadata & diagnostics', () => {
  it('getFeedbackTypes exposes the five selectable types with i18n label keys', () => {
    const manager = makeManager();

    const types = manager.getFeedbackTypes();

    expect(types.map((t) => t.type)).toEqual([
      'bug',
      'feature',
      'improvement',
      'question',
      'other',
    ]);
    // Labels are i18n keys (resolved by the screen), never hardcoded strings.
    for (const entry of types) {
      expect(entry.labelKey).toBe(`feedback.types.${entry.type}`);
      expect(entry.icon).toBeTruthy();
    }
  });

  it('getAppContext reflects the latest updateContext call and defaults the screen', () => {
    const manager = makeManager();
    // Default screen before any update.
    expect(manager.getAppContext().currentScreen).toBe('Dashboard');

    manager.updateContext({ screen: 'Voting', userId: 'u-7' });
    const ctx = manager.getAppContext();

    expect(ctx.currentScreen).toBe('Voting');
    expect(ctx.userId).toBe('u-7');
    expect(ctx.buildingId).toBeUndefined();
    expect(typeof ctx.timestamp).toBe('string');
    expect(ctx.sessionDuration).toBeGreaterThanOrEqual(0);
  });

  it('getDeviceInfo carries the version/build passed to the constructor', () => {
    const manager = makeManager();

    const info = manager.getDeviceInfo();

    expect(['ios', 'android']).toContain(info.platform);
    expect(info.appVersion).toBe('1.0.0');
    expect(info.buildNumber).toBe('100');
    expect(typeof info.osVersion).toBe('string');
    expect(typeof info.locale).toBe('string');
  });

  it('generateDiagnosticReport embeds device + context fields as human-readable text', () => {
    const manager = makeManager();
    manager.updateContext({ screen: 'Documents' });

    const report = manager.generateDiagnosticReport();

    expect(report).toContain('=== Device Information ===');
    expect(report).toContain('App Version: 1.0.0');
    expect(report).toContain('Build Number: 100');
    expect(report).toContain('=== App Context ===');
    expect(report).toContain('Current Screen: Documents');
  });
});

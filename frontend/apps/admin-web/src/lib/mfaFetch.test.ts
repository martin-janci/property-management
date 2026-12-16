import { afterEach, describe, expect, it, vi } from 'vitest';

import { fetchWithMfa, registerMfaChallengeHandler } from './mfaFetch';

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

afterEach(() => {
  registerMfaChallengeHandler(null);
  vi.restoreAllMocks();
});

describe('fetchWithMfa', () => {
  it('retries once after a successful MFA challenge', async () => {
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(jsonResponse(401, { error: 'mfa_required' }))
      .mockResolvedValueOnce(jsonResponse(200, [{ id: 'u1' }]));
    const handler = vi.fn().mockResolvedValue(true);
    registerMfaChallengeHandler(handler);

    const res = await fetchWithMfa('/api/v1/admin/principals', { credentials: 'include' });

    expect(handler).toHaveBeenCalledTimes(1);
    expect(fetchSpy).toHaveBeenCalledTimes(2);
    expect(res.status).toBe(200);
  });

  it('returns the original 401 when the challenge is cancelled', async () => {
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(jsonResponse(401, { error: 'mfa_required' }));
    registerMfaChallengeHandler(vi.fn().mockResolvedValue(false));

    const res = await fetchWithMfa('/api/v1/admin/principals');

    expect(fetchSpy).toHaveBeenCalledTimes(1);
    expect(res.status).toBe(401);
    // Body is still readable by the caller.
    expect(await res.json()).toEqual({ error: 'mfa_required' });
  });

  it('does not prompt for a 401 that is not mfa_required', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
      jsonResponse(401, { error: 'unauthorized' })
    );
    const handler = vi.fn().mockResolvedValue(true);
    registerMfaChallengeHandler(handler);

    const res = await fetchWithMfa('/api/v1/admin/principals');

    expect(handler).not.toHaveBeenCalled();
    expect(res.status).toBe(401);
  });

  it('passes responses through untouched when no handler is registered', async () => {
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce({ ok: false, status: 401 } as Response);

    const res = await fetchWithMfa('/api/v1/admin/principals');

    expect(fetchSpy).toHaveBeenCalledTimes(1);
    expect(res.status).toBe(401);
  });
});

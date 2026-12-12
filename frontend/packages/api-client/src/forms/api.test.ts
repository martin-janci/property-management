/**
 * Forms client wiring for duplicate / download tracking (round 34).
 *
 * Backend: `POST /api/v1/forms/{id}/duplicate` and
 * `POST /api/v1/forms/{id}/download` (routes/forms/mod.rs).
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { createFormsApi } from './api';

let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
  fetchMock = vi
    .fn()
    .mockResolvedValue({ ok: true, json: async () => ({ id: 'f-2', message: 'ok' }) });
  vi.stubGlobal('fetch', fetchMock);
});

const api = () => createFormsApi({ baseUrl: 'http://api', accessToken: 'tok' });

describe('forms client', () => {
  it('duplicate → POST /api/v1/forms/{id}/duplicate', async () => {
    const res = await api().duplicate('f-1');
    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe('http://api/api/v1/forms/f-1/duplicate');
    expect(init.method).toBe('POST');
    expect(res.id).toBe('f-2');
  });

  it('recordDownload → POST /api/v1/forms/{id}/download', async () => {
    await api().recordDownload('f-1');
    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe('http://api/api/v1/forms/f-1/download');
    expect(init.method).toBe('POST');
  });
});

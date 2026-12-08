/**
 * Route wiring of the migration import client (round 34).
 *
 * The api-server mounts `routes::migration::router()` at `/api/v1/migration`
 * (templates at `/templates/*`, import jobs at `/import/*`). There is no
 * `/api/v1/import` base, no `/jobs/{id}/progress` and no `/jobs/{id}/start`.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { clearTokenProvider, setTokenProvider } from '../auth';
import * as api from './api';

function lastCall(): { url: string; init: RequestInit } {
  const calls = vi.mocked(fetch).mock.calls;
  const call = calls[calls.length - 1];
  if (!call) throw new Error('fetch was not called');
  const resolved = new URL(String(call[0]), 'http://origin.invalid');
  return { url: resolved.pathname + resolved.search, init: (call[1] ?? {}) as RequestInit };
}

function okJson(body: unknown): Response {
  return { ok: true, status: 200, json: async () => body } as Response;
}

describe('migration api client', () => {
  beforeEach(() => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(okJson({}));
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('targets the /api/v1/migration router', async () => {
    await api.listTemplates();
    expect(lastCall().url).toBe('/api/v1/migration/templates');

    await api.listJobs({ status: 'failed' });
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs?status=failed');

    await api.getJob('j-1');
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs/j-1');

    await api.getJobErrors('j-1');
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs/j-1/errors');

    await api.cancelImport('j-1');
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs/j-1/cancel');

    await api.getImportPreview('j-1');
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs/j-1/preview');

    await api.validateImport('j-1');
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs/j-1/validate');
  });

  it('sends the Authorization header via the shared auth providers', async () => {
    setTokenProvider(() => 'tok-123');
    try {
      await api.listTemplates();
      const headers = new Headers(lastCall().init.headers);
      expect(headers.get('Authorization')).toBe('Bearer tok-123');
    } finally {
      clearTokenProvider();
    }
  });

  it('startImport approves the job (no /start route)', async () => {
    await api.startImport({ jobId: 'j-1', acknowledgeWarnings: true });
    const { url, init } = lastCall();
    expect(url).toBe('/api/v1/migration/import/jobs/j-1/approve');
    expect(init.method).toBe('POST');
    expect(JSON.parse(String(init.body))).toEqual({ job_id: 'j-1', acknowledge_warnings: true });
  });

  it('getJobProgress reads the job status (no /progress route) and maps it', async () => {
    vi.mocked(fetch).mockResolvedValueOnce(
      okJson({
        id: 'j-1',
        status: 'importing',
        filename: 'f.csv',
        template_name: 't',
        progress_percent: 40,
        total_rows: 10,
        processed_rows: 4,
        successful_rows: 3,
        failed_rows: 1,
        skipped_rows: 0,
        started_at: null,
        completed_at: null,
        estimated_remaining_seconds: 12,
      })
    );
    const progress = await api.getJobProgress('j-1');
    expect(lastCall().url).toBe('/api/v1/migration/import/jobs/j-1');
    expect(progress).toEqual({
      jobId: 'j-1',
      status: 'importing',
      progress: 40,
      processedRows: 4,
      totalRows: 10,
      importedRows: 3,
      failedRows: 1,
      estimatedTimeRemaining: 12,
    });
  });
});

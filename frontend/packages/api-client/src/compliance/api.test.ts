/**
 * Contract test for the compliance/AML-DSA client's base paths (#3149).
 *
 * The AML, DSA, AND content-moderation handlers are ALL mounted on the
 * api-server at `/api/v1/aml-dsa` (`routes::aml_dsa::router()` —
 * `backend/servers/api-server/src/routes/aml_dsa/mod.rs`). The
 * `/api/v1/compliance` router (`routes::compliance::router()`) serves only
 * audit-logs / gdpr / security and has NO `/moderation/*` routes. The
 * hand-maintained client originally sent every call to `/api/v1/compliance`,
 * so the whole `aml/*` + `dsa/*` + `moderation/*` surface 404'd. These
 * assertions pin each function to the router that actually mounts it so the
 * routing can't silently regress.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { assignModerationCase, generateDsaReport } from './api';

const AML_DSA_BASE = '/api/v1/aml-dsa';
const COMPLIANCE_BASE = '/api/v1/compliance';

let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
  vi.clearAllMocks();
  fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => ({}) });
  vi.stubGlobal('fetch', fetchMock);
});

function calledUrl(): string {
  return String(fetchMock.mock.calls[0][0]);
}

describe('compliance client base paths (#3149)', () => {
  it('AML calls target the /api/v1/aml-dsa router', async () => {
    const api = await import('./api');
    await api.listAmlAssessments();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/aml/assessments`);
    fetchMock.mockClear();

    await api.getAmlThresholds();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/aml/thresholds`);
    fetchMock.mockClear();

    await api.getCountryRisks();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/aml/country-risks`);
    fetchMock.mockClear();

    await api.reviewAmlAssessment('a-1', { decision: 'approve', notes: 'n' });
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/aml/assessments/a-1/review`);
  });

  it('DSA calls target the /api/v1/aml-dsa router', async () => {
    const api = await import('./api');
    await api.listDsaReports();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/dsa/reports`);
    fetchMock.mockClear();

    await api.getDsaMetrics();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/dsa/metrics`);
    fetchMock.mockClear();

    await generateDsaReport({ report_type: 'quarterly' } as never);
    expect(calledUrl()).toMatch(/\/api\/v1\/aml-dsa\/dsa\/reports$/);
    expect(fetchMock.mock.calls[0][1]?.method).toBe('POST');
    fetchMock.mockClear();

    await api.publishDsaReport('r-1');
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/dsa/reports/r-1/publish`);
    fetchMock.mockClear();

    await api.downloadDsaReportPdf('r-1');
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/dsa/reports/r-1/download`);
  });

  it('moderation calls target the /api/v1/aml-dsa router', async () => {
    await assignModerationCase('c-1');
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/moderation/cases/c-1/assign`);
    // and must NOT land on the compliance router (no /moderation/* there)
    expect(calledUrl()).not.toContain(`${COMPLIANCE_BASE}/moderation`);
  });

  // #3157: the base path landed in #3150 but the moderation sub-paths were
  // still wrong, so list + stats kept 404'ing. The server mounts the queue
  // list at `/moderation/queue` and its stats at `/moderation/queue/stats`
  // (`routes::aml_dsa::router()` in
  // `backend/servers/api-server/src/routes/aml_dsa/mod.rs`) — NOT
  // `/moderation/cases` / `/moderation/stats`. Pin the exact sub-paths.
  it('moderation list + stats use the real queue sub-paths (#3157)', async () => {
    const api = await import('./api');

    await api.listModerationCases();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/moderation/queue`);
    // the queue list is NOT served at /moderation/cases (that's the per-case
    // detail prefix: /moderation/cases/{id})
    expect(calledUrl()).not.toMatch(/\/moderation\/cases(\?|$)/);
    fetchMock.mockClear();

    await api.getModerationStats();
    expect(calledUrl()).toContain(`${AML_DSA_BASE}/moderation/queue/stats`);
    expect(calledUrl()).not.toMatch(/\/moderation\/stats(\?|$)/);
  });
});

describe('initiateEdd (round 34)', () => {
  it('POSTs the backend body to /aml-dsa/edd and records the reason as a note', async () => {
    fetchMock.mockResolvedValueOnce({ ok: true, json: async () => ({ id: 'edd-1' }) });
    const api = await import('./api');
    const edd = await api.initiateEdd({
      assessment_id: 'a-1',
      party_id: 'p-1',
      reason: '  high risk  ',
    });

    expect(edd.id).toBe('edd-1');
    expect(fetchMock).toHaveBeenCalledTimes(2);
    const [url1, init1] = fetchMock.mock.calls[0];
    expect(String(url1)).toMatch(/\/api\/v1\/aml-dsa\/edd$/);
    expect(init1.method).toBe('POST');
    expect(JSON.parse(init1.body)).toEqual({
      aml_assessment_id: 'a-1',
      party_id: 'p-1',
      documents_requested: [],
    });
    const [url2, init2] = fetchMock.mock.calls[1];
    expect(String(url2)).toContain(`${AML_DSA_BASE}/edd/edd-1/notes`);
    expect(JSON.parse(init2.body)).toEqual({ content: 'high risk' });
  });

  it('skips the note when the reason is blank', async () => {
    fetchMock.mockResolvedValueOnce({ ok: true, json: async () => ({ id: 'edd-2' }) });
    const api = await import('./api');
    await api.initiateEdd({ assessment_id: 'a-1', party_id: 'p-1', reason: '   ' });
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});

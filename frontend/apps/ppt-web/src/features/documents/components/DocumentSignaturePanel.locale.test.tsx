/// <reference types="vitest/globals" />
/**
 * i18n regression (code-review: ppt-web documents i18n hardcoded).
 *
 * `DocumentSignaturePanel` formatted signature-request / signed-at timestamps
 * with a hardcoded `toLocaleString('en-US', …)`, so on a Slovak / Czech /
 * German / Polish / Hungarian UI the dates rendered in US English regardless
 * of the active locale — every other date in the documents feature threads
 * `i18n.language`. This asserts the panel formats with the active UI locale.
 */

import { render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DocumentSignaturePanel } from './DocumentSignaturePanel';

const useSignatureRequestsMock = vi.fn();

vi.mock('@ppt/api-client', () => ({
  useSignatureRequests: (documentId: string) => useSignatureRequestsMock(documentId),
  useCreateSignatureRequest: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
    isError: false,
    error: null,
  }),
  useSendSignatureReminder: () => ({
    mutate: vi.fn(),
    isPending: false,
    isSuccess: false,
    data: undefined,
    error: null,
  }),
  useCancelSignatureRequest: () => ({ mutate: vi.fn(), isPending: false, error: null }),
}));

// Active UI locale is German — the panel must honour it, not fall back to en-US.
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (_key: string, second?: unknown) => {
      if (typeof second === 'string') return second;
      if (second && typeof second === 'object') {
        const { defaultValue, ...vars } = second as Record<string, unknown>;
        let out = String(defaultValue ?? _key);
        for (const [k, v] of Object.entries(vars)) {
          out = out.replace(new RegExp(`{{${k}}}`, 'g'), String(v));
        }
        return out;
      }
      return _key;
    },
    i18n: { language: 'de-DE' },
  }),
}));

beforeEach(() => {
  vi.clearAllMocks();
  useSignatureRequestsMock.mockReturnValue({
    data: {
      signature_requests: [
        {
          id: 'req-1',
          document_id: 'doc-1',
          organization_id: 'org-1',
          status: 'pending',
          subject: 'Contract',
          signers: [
            {
              email: 'a@example.com',
              name: 'Alice',
              order: 0,
              status: 'signed',
              signed_at: '2026-06-02T09:00:00Z',
            },
          ],
          created_by: 'u-1',
          created_at: '2026-06-01T10:00:00Z',
          updated_at: '2026-06-01T10:00:00Z',
        },
      ],
      total: 1,
    },
    isLoading: false,
    error: null,
    refetch: vi.fn(),
  });
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('DocumentSignaturePanel locale', () => {
  it('formats request timestamps with the active UI locale, not hardcoded en-US', () => {
    const spy = vi.spyOn(Date.prototype, 'toLocaleString');
    render(<DocumentSignaturePanel documentId="doc-1" />);

    expect(spy).toHaveBeenCalled();
    const locales = spy.mock.calls.map((c) => c[0]);
    // Every formatted date uses the active locale…
    expect(locales).toContain('de-DE');
    // …and none is pinned to the previously hardcoded en-US.
    expect(locales).not.toContain('en-US');
  });
});

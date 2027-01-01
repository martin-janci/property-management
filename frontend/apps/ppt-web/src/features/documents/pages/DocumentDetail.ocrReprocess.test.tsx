/// <reference types="vitest/globals" />
/**
 * Regression test for the "OCR reprocess silent failure" code-review finding.
 *
 * DocumentDetail wires the OCR "Retry" action to `reprocessOcr.mutate(doc.id)`
 * — a fire-and-forget TanStack mutation. When that request rejects, the
 * rejection is recorded on the mutation object but nothing in the UI reacted
 * to `reprocessOcr.isError`, so a failed retry looked like a no-op: the spinner
 * stopped, the status stayed "failed", and the user got no feedback.
 *
 * This pins the fix: a failed reprocess surfaces an inline error message
 * (mirroring the sibling DocumentSummary's `error-message` pattern). It fails
 * against the pre-fix component (no error node rendered) and passes after.
 */

import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// ─── network boundary: @ppt/api-client hooks ────────────────────────────────
const useDocumentMock = vi.fn();
const useDocumentClassificationMock = vi.fn();
const useDocumentVersionsMock = vi.fn();
const useReprocessOcrMock = vi.fn();

vi.mock('@ppt/api-client', () => ({
  useDocument: (id: string) => useDocumentMock(id),
  useDocumentClassification: (id: string) => useDocumentClassificationMock(id),
  useDocumentVersions: (id: string) => useDocumentVersionsMock(id),
  useReprocessOcr: () => useReprocessOcrMock(),
}));

// ─── leaf presentational children (irrelevant to the reprocess-error logic) ──
vi.mock('../components/ClassificationBadge', () => ({
  ClassificationUI: () => null,
}));
vi.mock('../components/DocumentSharePanel', () => ({
  DocumentSharePanel: () => null,
}));
vi.mock('../components/DocumentSignaturePanel', () => ({
  DocumentSignaturePanel: () => null,
}));
vi.mock('../components/DocumentSummary', () => ({
  DocumentSummary: () => null,
}));
// The error banner under test is rendered by DocumentDetail itself, not by the
// OCR status child, so the child is safely stubbed out.
vi.mock('../components/OcrStatusBadge', () => ({
  OcrProcessingStatus: () => null,
}));
vi.mock('../hooks/useDocumentDownload', () => ({
  useDocumentDownload: () => ({ download: vi.fn(), isDownloading: false }),
}));

// Minimal i18next-compatible `t`: returns the key unless a default string is
// provided, matching the fallback path the component relies on.
function fakeT(key: string, defaultOrOpts?: string | Record<string, unknown>): string {
  if (typeof defaultOrOpts === 'string') return defaultOrOpts;
  return key;
}

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: fakeT, i18n: { language: 'en' } }),
}));

import { DocumentDetail } from './DocumentDetail';

/** A loaded document with a failed OCR status so the OCR card renders. */
function loadedDocument() {
  return {
    data: {
      document: {
        title: 'Faktúra.pdf',
        category: 'invoice',
        file_name: 'faktura.pdf',
        size_bytes: 2048,
        created_at: '2025-01-01T00:00:00Z',
        updated_at: '2025-01-02T00:00:00Z',
        ocr_status: 'failed',
      },
    },
    isLoading: false,
    error: null,
    refetch: vi.fn(),
  };
}

beforeEach(() => {
  useDocumentMock.mockReturnValue(loadedDocument());
  useDocumentClassificationMock.mockReturnValue({ data: undefined, isLoading: false, error: null });
  useDocumentVersionsMock.mockReturnValue({ data: [], isLoading: false, error: null });
});

afterEach(() => {
  vi.clearAllMocks();
});

describe('DocumentDetail OCR reprocess failure', () => {
  it('surfaces an alert when the OCR reprocess mutation fails', () => {
    useReprocessOcrMock.mockReturnValue({
      mutate: vi.fn(),
      isPending: false,
      isError: true,
      error: new Error('500 Internal Server Error'),
    });

    render(<DocumentDetail documentId="doc-1" />);

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('ocrStatus.reprocessFailed');
  });

  it('shows no reprocess error alert when the mutation has not failed', () => {
    useReprocessOcrMock.mockReturnValue({
      mutate: vi.fn(),
      isPending: false,
      isError: false,
      error: null,
    });

    render(<DocumentDetail documentId="doc-1" />);

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

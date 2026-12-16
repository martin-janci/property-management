import { type ApiDocument, pickDocumentType, toUiDocument } from './DocumentsScreen';
import { DOCUMENTS_PAGE_SIZE, fetchAllDocuments } from './documentModel';

// Regression for PR #918 (High #4): DocumentsScreen previously mapped the
// legacy `name`/`file_path`/`content_type`/`uploaded_at` fields, but the
// backend `DocumentSummary` returns `title`/`file_name`/`mime_type`/
// `created_at`/`folder_id`. The wrong mapping left names blank, type icons
// generic, and folder grouping broken. These tests pin the corrected
// field mapping so the contract can't silently regress again.

const baseDoc: ApiDocument = {
  id: 'doc-1',
  title: 'Building Rules',
  category: 'general',
  file_name: 'rules.pdf',
  mime_type: 'application/pdf',
  size_bytes: 2048,
  folder_id: 'folder-9',
  created_at: '2026-05-01T10:00:00Z',
};

describe('toUiDocument (PR #918 field mapping)', () => {
  it('maps backend summary fields onto the UI Document shape', () => {
    expect(toUiDocument(baseDoc)).toEqual({
      id: 'doc-1',
      name: 'Building Rules', // from `title`, NOT legacy `name`
      type: 'pdf',
      size: 2048, // from `size_bytes`
      createdAt: '2026-05-01T10:00:00Z',
      updatedAt: '2026-05-01T10:00:00Z', // summary has no separate upload ts
      parentId: 'folder-9', // from `folder_id`
      downloadUrl: undefined, // not present on the summary
      children: undefined,
    });
  });

  it('uses `title` for the name even when it differs from file_name', () => {
    const ui = toUiDocument({ ...baseDoc, title: 'Q1 Budget', file_name: 'budget-q1.xlsx' });
    expect(ui.name).toBe('Q1 Budget');
  });

  it('defaults parentId to null when folder_id is absent', () => {
    const { folder_id, ...withoutFolder } = baseDoc;
    expect(toUiDocument(withoutFolder).parentId).toBeNull();
  });
});

describe('pickDocumentType (PR #918 uses mime_type + file_name)', () => {
  it.each([
    ['application/pdf', 'rules.pdf', 'pdf'],
    ['image/png', 'photo.png', 'image'],
    ['application/vnd.ms-excel', 'sheet.xlsx', 'spreadsheet'],
    ['text/plain', 'notes.txt', 'document'],
  ] as const)('classifies mime %s -> %s', (mime_type, file_name, expected) => {
    expect(pickDocumentType({ ...baseDoc, mime_type, file_name })).toBe(expected);
  });

  it('falls back to the file_name extension when mime_type is unhelpful', () => {
    expect(pickDocumentType({ ...baseDoc, mime_type: '', file_name: 'scan.PDF' })).toBe('pdf');
  });

  it('classifies spreadsheets by extension when mime is generic', () => {
    expect(
      pickDocumentType({ ...baseDoc, mime_type: 'application/octet-stream', file_name: 'data.csv' })
    ).toBe('spreadsheet');
  });
});

describe('fetchAllDocuments (reads every page of the list)', () => {
  const doc = (i: number): ApiDocument => ({
    id: `d${i}`,
    title: `Doc ${i}`,
    category: 'other',
    file_name: `d${i}.pdf`,
    mime_type: 'application/pdf',
    size_bytes: 1,
    folder_id: null,
    created_at: '2026-01-01T00:00:00Z',
  });

  it('keeps requesting pages until the reported total is reached', async () => {
    const all = Array.from({ length: 230 }, (_, i) => doc(i));
    const paths: string[] = [];
    const result = await fetchAllDocuments(['folder_id=f1'], async (path) => {
      paths.push(path);
      const offset = Number(/offset=(\d+)/.exec(path)?.[1] ?? 0);
      const documents = all.slice(offset, offset + DOCUMENTS_PAGE_SIZE);
      return { documents, count: documents.length, total: all.length };
    });

    expect(paths).toEqual([
      '/api/v1/documents?folder_id=f1&limit=100&offset=0',
      '/api/v1/documents?folder_id=f1&limit=100&offset=100',
      '/api/v1/documents?folder_id=f1&limit=100&offset=200',
    ]);
    expect(result.documents).toHaveLength(230);
    expect(result.total).toBe(230);
  });

  it('makes a single request when the first page is short', async () => {
    const request = jest.fn(async () => ({ documents: [doc(1)], count: 1, total: 1 }));
    const result = await fetchAllDocuments([], request);
    expect(request).toHaveBeenCalledTimes(1);
    expect(request).toHaveBeenCalledWith('/api/v1/documents?limit=100&offset=0');
    expect(result.documents).toHaveLength(1);
  });

  it('tolerates a malformed body', async () => {
    const result = await fetchAllDocuments([], async () => undefined);
    expect(result).toEqual({ documents: [], count: 0, total: 0 });
  });
});

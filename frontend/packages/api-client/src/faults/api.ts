/**
 * Fault API client functions (Epic 4: Fault Reporting & Resolution).
 */

import { createUploadUrl, deleteUploadedFile, uploadFileToPresignedUrl } from '../documents/api';
import { authenticatedFetch } from '../lib/fetch';
import type {
  AddCommentRequest,
  AddFaultAttachmentRequest,
  AddWorkNoteRequest,
  AiSuggestionResponse,
  CreateFaultRequest,
  CreateFaultResponse,
  FaultAttachment,
  FaultComment,
  FaultDetailResponse,
  FaultListQuery,
  FaultListResponse,
  FaultStatistics,
  FaultSummary,
  FaultTimelineEntry,
  MyFaultsQuery,
  ResolveFaultRequest,
  TriageFaultRequest,
  UpdateFaultRequest,
} from './types';

const API_BASE = '/api/v1/faults';

/** Helper to build query string from params */
function buildQueryString(
  params: Record<string, string | number | boolean | undefined | null>
): string {
  const searchParams = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== null && value !== '') {
      searchParams.append(key, String(value));
    }
  }
  const query = searchParams.toString();
  return query ? `?${query}` : '';
}

/** Generic fetch wrapper with error handling */
async function fetchApi<T>(url: string, options?: RequestInit): Promise<T> {
  const response = await authenticatedFetch(url, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      ...options?.headers,
    },
  });

  if (!response.ok) {
    const error = await response.json().catch(() => ({ message: 'Request failed' }));
    throw new Error(error.message || `HTTP ${response.status}`);
  }

  // 204 No Content (e.g. DELETE /faults/{id}/attachments/{attachment_id}):
  // there is no body, and parsing one would turn a successful call into a
  // rejected promise.
  if (response.status === 204) {
    return undefined as T;
  }
  return response.json();
}

/**
 * The fault mutation routes (update / triage / assign / resolve / confirm /
 * reopen) answer `FaultActionResponse { message, fault }`. Unwrap the fault
 * row so callers get the entity itself; a bare fault payload passes through.
 */
function unwrapFault(response: unknown): FaultSummary {
  const r = response as { fault?: unknown } | null | undefined;
  if (r && typeof r === 'object' && r.fault && typeof r.fault === 'object') {
    return r.fault as FaultSummary;
  }
  return response as FaultSummary;
}

async function faultAction(
  url: string,
  method: 'POST' | 'PUT',
  body?: unknown
): Promise<FaultSummary> {
  return unwrapFault(
    await fetchApi<unknown>(url, {
      method,
      ...(body !== undefined ? { body: JSON.stringify(body) } : {}),
    })
  );
}

// ============================================================================
// Fault CRUD Operations
// ============================================================================

/**
 * List faults with optional filters.
 *
 * The server paginates with `limit` / `offset` (`ListFaultsQuery` has no
 * `page`), so the 1-based `page` is translated to an offset; an explicit
 * `offset` wins.
 */
export async function listFaults(query: FaultListQuery = {}): Promise<FaultListResponse> {
  const pageOffset =
    query.page && query.page > 1 && query.limit ? (query.page - 1) * query.limit : undefined;
  const queryString = buildQueryString({
    building_id: query.building_id,
    status: query.status,
    category: query.category,
    priority: query.priority,
    assigned_to: query.assigned_to,
    search: query.search,
    limit: query.limit,
    offset: query.offset ?? pageOffset,
  });
  return fetchApi<FaultListResponse>(`${API_BASE}${queryString}`);
}

/**
 * List the faults reported by the currently authenticated user.
 *
 * Hits `GET /api/v1/faults/my`, where the reporter filter is applied
 * server-side (from the request principal) *before* `limit`. This is the
 * correct primitive for "my faults" surfaces: it returns the user's own
 * most-recent faults rather than filtering a capped, org-wide list on the
 * client (which can hide a resident's faults behind newer third-party ones).
 */
export async function listMyFaults(query: MyFaultsQuery = {}): Promise<FaultListResponse> {
  const queryString = buildQueryString({
    limit: query.limit,
    offset: query.offset,
  });
  return fetchApi<FaultListResponse>(`${API_BASE}/my${queryString}`);
}

/** Get fault by ID with full details */
export async function getFault(id: string): Promise<FaultDetailResponse> {
  return fetchApi<FaultDetailResponse>(`${API_BASE}/${id}`);
}

/** Create a new fault */
export async function createFault(data: CreateFaultRequest): Promise<CreateFaultResponse> {
  return fetchApi<CreateFaultResponse>(API_BASE, {
    method: 'POST',
    body: JSON.stringify(data),
  });
}

/** Update an existing fault */
export async function updateFault(id: string, data: UpdateFaultRequest): Promise<FaultSummary> {
  return faultAction(`${API_BASE}/${id}`, 'PUT', data);
}

/**
 * Withdraw a fault report that has not been triaged yet (reporter only).
 * The server closes it with a "withdrawn by reporter" timeline note.
 */
export async function withdrawFault(id: string): Promise<void> {
  await fetchApi<unknown>(`${API_BASE}/${id}/withdraw`, { method: 'POST' });
}

// ============================================================================
// Fault Status Operations
// ============================================================================

/** Triage a fault (set priority/category/assignment) */
export async function triageFault(id: string, data: TriageFaultRequest): Promise<FaultSummary> {
  return faultAction(`${API_BASE}/${id}/triage`, 'POST', data);
}

/** Assign a fault to a user */
export async function assignFault(id: string, assignedTo: string): Promise<FaultSummary> {
  return faultAction(`${API_BASE}/${id}/assign`, 'POST', { assigned_to: assignedTo });
}

/** Resolve a fault */
export async function resolveFault(id: string, data: ResolveFaultRequest): Promise<FaultSummary> {
  return faultAction(`${API_BASE}/${id}/resolve`, 'POST', data);
}

/** Confirm fault resolution */
export async function confirmFault(id: string, rating?: number): Promise<FaultSummary> {
  return faultAction(`${API_BASE}/${id}/confirm`, 'POST', { rating });
}

/** Reopen a fault */
export async function reopenFault(id: string, reason: string): Promise<FaultSummary> {
  return faultAction(`${API_BASE}/${id}/reopen`, 'POST', { reason });
}

// ============================================================================
// Comments & Notes
// ============================================================================

/**
 * List comments and work notes on a fault.
 *
 * The api-server answers `GET /faults/{id}/comments` with the fault timeline
 * (`TimelineResponse { entries }`, internal entries only for managers), so the
 * `comment` / `work_note` entries are picked out and mapped to `FaultComment`.
 */
export async function listFaultComments(faultId: string): Promise<FaultComment[]> {
  const response = await fetchApi<{ entries?: FaultTimelineEntry[] }>(
    `${API_BASE}/${faultId}/comments`
  );
  return (response.entries ?? [])
    .filter((e) => e.action === 'comment' || e.action === 'work_note')
    .map((e) => ({
      id: e.id,
      fault_id: e.fault_id,
      author_id: e.user_id,
      author_name: e.user_name ?? undefined,
      content: e.note ?? '',
      is_internal: e.is_internal,
      kind: e.action === 'work_note' ? 'work_note' : 'comment',
      created_at: e.created_at,
    }));
}

/** POST that answers with an empty body (201/204) — no JSON to parse. */
async function postNoContent(url: string, body: unknown): Promise<void> {
  const response = await authenticatedFetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    const error = await response.json().catch(() => ({ message: 'Request failed' }));
    throw new Error(error.message || `HTTP ${response.status}`);
  }
}

/**
 * Add a comment to a fault. The api-server reads the body as `note` (not
 * `content`) and answers `201 Created` with no body.
 */
export async function addComment(faultId: string, data: AddCommentRequest): Promise<void> {
  await postNoContent(`${API_BASE}/${faultId}/comments`, {
    note: data.content,
    is_internal: data.is_internal ?? false,
  });
}

/**
 * Add a work note to a fault (manager or assigned technician). Body field is
 * `note`; the api-server answers `201 Created` with no body.
 */
export async function addWorkNote(faultId: string, data: AddWorkNoteRequest): Promise<void> {
  await postNoContent(`${API_BASE}/${faultId}/work-notes`, { note: data.content });
}

// ============================================================================
// Attachments
// ============================================================================

/** List attachments on a fault */
export async function listAttachments(faultId: string): Promise<FaultAttachment[]> {
  const response = await fetchApi<{ attachments: FaultAttachment[] }>(
    `${API_BASE}/${faultId}/attachments`
  );
  return response.attachments;
}

/**
 * Upload a file and attach it to a fault (gap audit R6 P1-10).
 *
 * Same presigned flow as documents and the mobile app:
 *   1. `POST /api/v1/documents/upload-url` → presigned PUT URL + org-scoped key;
 *   2. PUT the bytes straight to storage;
 *   3. `POST /api/v1/faults/{id}/attachments` with the key as `storage_url`.
 * When step 3 fails the uploaded object is deleted again (best effort).
 */
export async function addAttachment(faultId: string, file: File): Promise<FaultAttachment> {
  const presigned = await createUploadUrl({
    file_name: file.name,
    mime_type: file.type,
    size_bytes: file.size,
  });
  await uploadFileToPresignedUrl(presigned.url, file, presigned.content_type);

  const body: AddFaultAttachmentRequest = {
    filename: presigned.file_key.split('/').pop() ?? file.name,
    original_filename: file.name,
    content_type: presigned.content_type,
    size_bytes: file.size,
    storage_url: presigned.file_key,
  };
  try {
    return await fetchApi<FaultAttachment>(`${API_BASE}/${faultId}/attachments`, {
      method: 'POST',
      body: JSON.stringify(body),
    });
  } catch (err) {
    await deleteUploadedFile(presigned.file_key).catch(() => undefined);
    throw err;
  }
}

/** Delete an attachment from a fault */
export async function deleteAttachment(faultId: string, attachmentId: string): Promise<void> {
  await fetchApi<void>(`${API_BASE}/${faultId}/attachments/${attachmentId}`, {
    method: 'DELETE',
  });
}

// ============================================================================
// Timeline
// ============================================================================

/**
 * Get fault timeline.
 *
 * The backend has no `/faults/{id}/timeline` route; the timeline is embedded in
 * the fault detail payload (`GET /api/v1/faults/{id}` → `timeline`).
 */
export async function getFaultTimeline(faultId: string): Promise<FaultTimelineEntry[]> {
  const detail = await getFault(faultId);
  return detail.timeline ?? [];
}

// ============================================================================
// AI Suggestions (Epic 126)
// ============================================================================

/**
 * Get AI-suggested category and priority for a fault.
 * Call this after creating a fault to get recommendations.
 */
export async function getAiSuggestion(faultId: string): Promise<AiSuggestionResponse> {
  return fetchApi<AiSuggestionResponse>(`${API_BASE}/${faultId}/suggest`, {
    method: 'POST',
  });
}

/**
 * Accept AI suggestion for a fault.
 * Updates the fault with the suggested category and priority.
 */
export async function acceptAiSuggestion(
  faultId: string,
  suggestion: { category: string; priority?: string }
): Promise<FaultSummary> {
  // priority will be set via triage if provided
  return faultAction(`${API_BASE}/${faultId}`, 'PUT', { category: suggestion.category });
}

// ============================================================================
// Statistics
// ============================================================================

/** Get fault statistics */
export async function getFaultStatistics(
  buildingId?: string,
  dateFrom?: string,
  dateTo?: string
): Promise<FaultStatistics> {
  const query = buildQueryString({ building_id: buildingId, date_from: dateFrom, date_to: dateTo });
  const response = await fetchApi<{ statistics: FaultStatistics }>(
    `${API_BASE}/statistics${query}`
  );
  return response.statistics;
}

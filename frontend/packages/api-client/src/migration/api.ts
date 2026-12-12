/**
 * Migration Import API Client (Epic 90 - Frontend API Integration).
 * Originally from Epic 66, integrated as part of Epic 90.
 *
 * API functions for bulk data import functionality.
 *
 * Backend: `routes::migration::router()` nested at `/api/v1/migration`
 * (`backend/servers/api-server/src/routes/migration.rs`). Templates live at
 * `/templates/*`; import jobs at `/import/*`. All routes require platform
 * admin and a tenant context, so every call goes through the shared
 * authenticated fetch (Authorization + X-Tenant-ID).
 */

import { applyAuthHeaders } from '../auth';
import { client } from '../generated/client.gen';
import { authenticatedFetch } from '../lib/fetch';
import type {
  ApproveImportResponse,
  ImportJobListResponse,
  ImportJobProgress,
  ImportJobResponse,
  ImportJobStatusRaw,
  ImportPreviewResult,
  ImportTemplateListResponse,
  ImportTemplateResponse,
  RetryImportRequest,
  StartImportRequest,
  TemplateDownloadResponse,
  UploadImportResponse,
} from './types';

const API_BASE = '/api/v1/migration';
const IMPORT_BASE = `${API_BASE}/import`;

async function fetchApi<T>(url: string, options: RequestInit = {}): Promise<T> {
  const response = await authenticatedFetch(url, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      ...options.headers,
    },
  });

  if (!response.ok) {
    const error = await response.json().catch(() => ({
      message: `Request failed with status ${response.status} ${response.statusText}`.trim(),
    }));
    throw new Error(error.message || `HTTP ${response.status} ${response.statusText}`.trim());
  }

  return response.json();
}

// Template operations
export async function listTemplates(): Promise<ImportTemplateListResponse> {
  return fetchApi(`${API_BASE}/templates`);
}

export async function getTemplate(id: string): Promise<ImportTemplateResponse> {
  return fetchApi(`${API_BASE}/templates/${id}`);
}

export async function downloadTemplate(
  id: string,
  format: 'csv' | 'xlsx'
): Promise<TemplateDownloadResponse> {
  return fetchApi(`${API_BASE}/templates/${id}/download?format=${format}`);
}

// Job operations
export async function listJobs(params?: {
  status?: string;
  limit?: number;
  offset?: number;
}): Promise<ImportJobListResponse> {
  const searchParams = new URLSearchParams();
  if (params?.status) searchParams.set('status', params.status);
  if (params?.limit) searchParams.set('limit', params.limit.toString());
  if (params?.offset) searchParams.set('offset', params.offset.toString());

  const queryString = searchParams.toString();
  return fetchApi(`${IMPORT_BASE}/jobs${queryString ? `?${queryString}` : ''}`);
}

export async function getJob(id: string): Promise<ImportJobResponse> {
  return fetchApi(`${IMPORT_BASE}/jobs/${id}`);
}

/**
 * Job progress. The backend has no `/progress` route; progress fields are part
 * of the job status payload (`GET /import/jobs/{id}`), mapped here.
 */
export async function getJobProgress(id: string): Promise<ImportJobProgress> {
  const job = await fetchApi<ImportJobStatusRaw>(`${IMPORT_BASE}/jobs/${id}`);
  return {
    jobId: job.id,
    status: job.status,
    progress: job.progress_percent,
    processedRows: job.processed_rows,
    totalRows: job.total_rows ?? 0,
    importedRows: job.successful_rows,
    failedRows: job.failed_rows,
    estimatedTimeRemaining: job.estimated_remaining_seconds ?? undefined,
  };
}

export async function getJobErrors(
  id: string
): Promise<{ errors: Array<{ row: number; column: string; message: string }> }> {
  return fetchApi(`${IMPORT_BASE}/jobs/${id}/errors`);
}

// Upload and import
export async function uploadFile(
  templateId: string,
  file: File,
  onProgress?: (progress: number) => void
): Promise<UploadImportResponse> {
  const formData = new FormData();
  // Backend multipart field names: `template_id`, `file`.
  formData.append('template_id', templateId);
  formData.append('file', file);

  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();

    xhr.upload.addEventListener('progress', (event) => {
      if (event.lengthComputable && onProgress) {
        const progress = Math.round((event.loaded / event.total) * 100);
        onProgress(progress);
      }
    });

    xhr.addEventListener('load', () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          const response = JSON.parse(xhr.responseText);
          resolve(response as UploadImportResponse);
        } catch {
          reject(new Error('Invalid response format'));
        }
      } else {
        try {
          const error = JSON.parse(xhr.responseText);
          reject(new Error(error.message || `HTTP ${xhr.status}`));
        } catch {
          reject(new Error(`HTTP ${xhr.status}`));
        }
      }
    });

    xhr.addEventListener('error', () => {
      reject(new Error('Network error occurred'));
    });

    xhr.addEventListener('abort', () => {
      reject(new Error('Upload was cancelled'));
    });

    xhr.open('POST', `${client.getConfig().baseUrl ?? ''}${IMPORT_BASE}/upload`);

    // Same Authorization + X-Tenant-ID source as every other api-client call.
    const authHeaders = new Headers();
    applyAuthHeaders(authHeaders);
    authHeaders.forEach((value, key) => {
      xhr.setRequestHeader(key, value);
    });

    xhr.send(formData);
  });
}

/** Validation preview for an uploaded job (`GET /import/jobs/{id}/preview`). */
export async function getImportPreview(jobId: string): Promise<ImportPreviewResult> {
  return fetchApi(`${IMPORT_BASE}/jobs/${jobId}/preview`);
}

/** Re-run validation for an uploaded job (`POST /import/jobs/{id}/validate`). */
export async function validateImport(jobId: string): Promise<ImportJobStatusRaw> {
  return fetchApi(`${IMPORT_BASE}/jobs/${jobId}/validate`, { method: 'POST' });
}

/**
 * Start (approve) a validated import. The backend has no `/start` route; the
 * import is executed via `POST /import/jobs/{id}/approve`.
 */
export async function startImport(request: StartImportRequest): Promise<ApproveImportResponse> {
  return fetchApi(`${IMPORT_BASE}/jobs/${request.jobId}/approve`, {
    method: 'POST',
    body: JSON.stringify({
      job_id: request.jobId,
      acknowledge_warnings: request.acknowledgeWarnings ?? false,
    }),
  });
}

/** Alias of {@link startImport} named after the backend route. */
export const approveImport = startImport;

export async function retryImport(request: RetryImportRequest): Promise<ImportJobResponse> {
  return fetchApi(`${IMPORT_BASE}/jobs/${request.jobId}/retry`, {
    method: 'POST',
    body: JSON.stringify({ skipFailedRows: request.skipFailedRows }),
  });
}

export async function cancelImport(jobId: string): Promise<void> {
  await fetchApi(`${IMPORT_BASE}/jobs/${jobId}/cancel`, { method: 'POST' });
}

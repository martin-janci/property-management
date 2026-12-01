/**
 * API Client Configuration
 *
 * Axios instance with interceptors for JWT token injection,
 * error transformation, and retry logic (Story 79.1).
 */

import axios, {
  type AxiosError,
  type AxiosInstance,
  type AxiosResponse,
  type InternalAxiosRequestConfig,
} from 'axios';
import { describeError } from './describeError';

// ============================================================================
// Types
// ============================================================================

/**
 * Backend error response structure.
 * Matches the ErrorResponse format from api-server.
 */
export interface ApiErrorResponse {
  requestId?: string;
  error: string;
  message: string;
  details?: Record<string, unknown>;
}

/**
 * Transformed API error for client-side handling.
 */
export interface ApiError extends Error {
  status: number;
  requestId?: string;
  code: string;
  details?: Record<string, unknown>;
  isRetryable: boolean;
}

/**
 * Token getter function type.
 * Will be provided by AuthContext integration.
 */
export type TokenGetter = () => string | null | Promise<string | null>;

/**
 * Called from the response interceptor when a request comes back 401.
 *
 * The handler is expected to perform a *single-flight* token refresh (so that
 * many concurrent 401s share one refresh round-trip) and resolve with the
 * rotated access token. The interceptor awaits it and, when a non-empty token
 * is returned, replays the original request exactly once with that token before
 * rejecting. Returning `null`/`undefined` (or throwing) means the session could
 * not be recovered — the interceptor then rejects the original request and the
 * handler is responsible for any session teardown (logout / redirect).
 */
export type UnauthorizedHandler = () =>
  | undefined
  | string
  | null
  | Promise<string | null | undefined>;

/**
 * API client configuration options.
 */
export interface ApiClientConfig {
  baseURL?: string;
  timeout?: number;
  getToken?: TokenGetter;
  onUnauthorized?: UnauthorizedHandler;
}

// ============================================================================
// Constants
// ============================================================================

/** Default API base URL from environment or fallback.
 * The '/api/v1' relative fallback is handled by Vite's dev-server proxy
 * (see vite.config.ts). In production VITE_API_URL must be set. */
const DEFAULT_BASE_URL = import.meta.env.VITE_API_URL || '/api/v1';

/** Default request timeout in milliseconds (30 seconds) */
const DEFAULT_TIMEOUT = 30000;

/** Maximum number of retries for transient failures */
const MAX_RETRIES = 3;

/** Initial delay between retries in milliseconds */
const INITIAL_RETRY_DELAY = 1000;

/**
 * Upper bound (ms) on a delay taken from a server `Retry-After` header.
 *
 * A server (or a hostile proxy) can send a very large `Retry-After` — a big
 * delta-seconds value or a far-future HTTP-date. We honor the header but clamp
 * it so a single transient 429/503 can't park a retry for minutes/hours and
 * leave the UI hanging. Past the cap we wait the cap, not the raw value. 60s is
 * comfortably longer than the exponential-backoff budget yet still bounded.
 */
const MAX_RETRY_AFTER_DELAY = 60_000;

/** HTTP status codes that should trigger a retry */
const RETRYABLE_STATUS_CODES = [408, 429, 500, 502, 503, 504];

/**
 * HTTP methods that are safe to auto-retry.
 *
 * Only safe / idempotent methods are retried automatically. POST, PUT and
 * PATCH are intentionally excluded: replaying them after a 5xx or a network
 * error (where the server may already have applied the write but the response
 * was lost) risks duplicate server-side writes. A request that is genuinely
 * idempotent may still opt in explicitly via `idempotent: true` on its axios
 * config — see {@link isMethodRetryable}.
 */
const RETRYABLE_METHODS = ['get', 'head', 'options', 'delete'];

// ============================================================================
// Helpers
// ============================================================================

/** Axios request config extended with our opt-in idempotency flag. */
type RetryableRequestConfig = InternalAxiosRequestConfig & {
  __retryCount?: number;
  /**
   * Guard so the 401 refresh-and-replay path fires at most once per request.
   * Without it, a replay that also 401s (fresh token still rejected) would loop
   * indefinitely.
   */
  __authRetried?: boolean;
  /** Opt-in: mark a non-safe request (e.g. POST/PUT/PATCH) as safe to retry. */
  idempotent?: boolean;
};

/**
 * Check if an error is retryable based on status code or network error.
 *
 * Note: this only classifies the *error* (transient vs. permanent). Whether a
 * request may actually be replayed also depends on its HTTP method — see
 * {@link isMethodRetryable}. The auto-retry loop requires both.
 */
function isRetryableError(error: AxiosError): boolean {
  // Network errors (no response) are retryable
  if (!error.response) {
    return true;
  }

  // Check if status code is in retryable list
  return RETRYABLE_STATUS_CODES.includes(error.response.status);
}

/**
 * Check whether a request may be auto-retried based on its HTTP method.
 *
 * Safe/idempotent methods (GET/HEAD/OPTIONS/DELETE) are retryable by default.
 * Non-safe methods (POST/PUT/PATCH) are only retried when the caller has
 * explicitly opted in with `idempotent: true` on the request config. This
 * guards against duplicate server-side writes on transient failures.
 */
function isMethodRetryable(config: InternalAxiosRequestConfig): boolean {
  if ((config as RetryableRequestConfig).idempotent) {
    return true;
  }
  const method = (config.method ?? 'get').toLowerCase();
  return RETRYABLE_METHODS.includes(method);
}

/**
 * Calculate delay for exponential backoff with jitter.
 */
function calculateRetryDelay(retryCount: number): number {
  const exponentialDelay = INITIAL_RETRY_DELAY * 2 ** retryCount;
  // Add random jitter (0-50% of delay) to prevent thundering herd
  const jitter = Math.random() * 0.5 * exponentialDelay;
  return exponentialDelay + jitter;
}

/**
 * Parse an HTTP `Retry-After` header into a delay in milliseconds.
 *
 * Supports both RFC 9110 forms:
 *   - delta-seconds: a non-negative integer number of seconds (e.g. `"120"`).
 *   - HTTP-date: an absolute instant (e.g. `"Wed, 21 Oct 2026 07:28:00 GMT"`);
 *     the delay is that instant minus `nowMs`.
 *
 * Returns the delay in milliseconds (never negative), or `null` when the header
 * is absent, blank, or unparsable — in which case the caller falls back to its
 * own exponential backoff. An HTTP-date already in the past yields `0` (retry
 * immediately) rather than `null`. The returned value is NOT capped here; the
 * caller clamps it to {@link MAX_RETRY_AFTER_DELAY}.
 */
function parseRetryAfter(headerValue: unknown, nowMs: number): number | null {
  // Axios normalises response header values to strings, but be defensive: a
  // bare non-negative number is treated as delta-seconds.
  if (typeof headerValue === 'number') {
    return Number.isFinite(headerValue) && headerValue >= 0 ? headerValue * 1000 : null;
  }
  if (typeof headerValue !== 'string') {
    return null;
  }
  const trimmed = headerValue.trim();
  if (trimmed === '') {
    return null;
  }
  // delta-seconds: a bare non-negative integer.
  if (/^\d+$/.test(trimmed)) {
    return Number(trimmed) * 1000;
  }
  // HTTP-date: RFC 9110 mandates an IMF-fixdate, which Date.parse understands.
  const parsed = Date.parse(trimmed);
  if (Number.isNaN(parsed)) {
    return null;
  }
  return Math.max(0, parsed - nowMs);
}

/**
 * Resolve the wait before the next retry.
 *
 * When the failed response carries a `Retry-After` header (429 and 503 commonly
 * set it), honor the server's requested delay — clamped to
 * {@link MAX_RETRY_AFTER_DELAY} — instead of backing off on our own schedule.
 * When the header is absent or unparsable, fall back to exponential backoff.
 */
function resolveRetryDelay(error: AxiosError, retryCount: number): number {
  const retryAfter = parseRetryAfter(error.response?.headers?.['retry-after'], Date.now());
  if (retryAfter !== null) {
    return Math.min(retryAfter, MAX_RETRY_AFTER_DELAY);
  }
  return calculateRetryDelay(retryCount);
}

/**
 * Sleep for a given number of milliseconds.
 */
function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Transform axios error to ApiError.
 */
function transformError(error: AxiosError<ApiErrorResponse>): ApiError {
  const status = error.response?.status || 0;
  const data = error.response?.data;

  const apiError = new Error(
    data?.message || error.message || 'An unexpected error occurred'
  ) as ApiError;

  apiError.name = 'ApiError';
  apiError.status = status;
  apiError.requestId = data?.requestId;
  apiError.code = data?.error || 'UNKNOWN_ERROR';
  apiError.details = data?.details;
  apiError.isRetryable = isRetryableError(error);

  return apiError;
}

// ============================================================================
// API Client Factory
// ============================================================================

/** Store for the token getter function */
let tokenGetter: TokenGetter | undefined;

/** Store for unauthorized callback */
let onUnauthorizedCallback: UnauthorizedHandler | undefined;

/**
 * Create and configure the axios instance.
 */
function createAxiosInstance(config: ApiClientConfig = {}): AxiosInstance {
  const instance = axios.create({
    baseURL: config.baseURL || DEFAULT_BASE_URL,
    timeout: config.timeout || DEFAULT_TIMEOUT,
    headers: {
      'Content-Type': 'application/json',
    },
  });

  // Store callbacks
  tokenGetter = config.getToken;
  onUnauthorizedCallback = config.onUnauthorized;

  // Request interceptor: Add JWT token to requests
  instance.interceptors.request.use(
    async (requestConfig: InternalAxiosRequestConfig) => {
      if (tokenGetter) {
        const token = await tokenGetter();
        if (token) {
          requestConfig.headers.Authorization = `Bearer ${token}`;
        }
      }
      return requestConfig;
    },
    (error: unknown) => Promise.reject(error)
  );

  // Response interceptor: Transform errors and handle retries
  instance.interceptors.response.use(
    (response: AxiosResponse) => response,
    async (error: AxiosError<ApiErrorResponse>) => {
      const config = error.config;

      // Handle unauthorized errors: await a single-flight token refresh and
      // replay the original request once with the rotated token.
      //
      // The previous behaviour fired `onUnauthorized()` without awaiting it and
      // let the 401 reject immediately (401 is not in the retryable list). The
      // refresh happened in the background, so the request that hit the expired
      // token always failed — TanStack Query retries could race or exhaust
      // before the rotated token landed, and raw getApiClient() consumers got a
      // hard rejection. Now we await the refresh and, on success, replay the
      // failed request exactly once (guarded by `__authRetried`). Concurrent
      // 401s share a single refresh because `onUnauthorized` (AuthContext) is
      // single-flight — every caller awaits the same in-flight refresh promise.
      if (error.response?.status === 401 && onUnauthorizedCallback) {
        const authConfig = config as RetryableRequestConfig | undefined;
        if (authConfig && !authConfig.__authRetried) {
          authConfig.__authRetried = true;
          // Per the UnauthorizedHandler contract (see its docstring), a handler
          // that *throws* means the session could not be recovered — treat it
          // exactly like a null/undefined return: swallow the thrown error and
          // fall through to reject with the transformed ApiError below. Letting
          // the raw thrown error propagate here would bypass
          // `transformError(error)`, so `isApiError()` would be false and the
          // `__authRetried` guard / retry loop would be skipped.
          let rotatedToken: string | null | undefined;
          try {
            rotatedToken = await onUnauthorizedCallback();
          } catch {
            rotatedToken = null;
          }
          if (rotatedToken) {
            // Inject the rotated token and replay the original request once.
            // The request interceptor also re-reads the (now refreshed) token
            // from storage, but setting it explicitly keeps the replay correct
            // for raw consumers configured without a token getter.
            authConfig.headers.Authorization = `Bearer ${rotatedToken}`;
            return instance.request(authConfig);
          }
          // No rotated token → session could not be recovered; fall through and
          // reject with the transformed ApiError (teardown handled by the
          // handler, e.g. logout + redirect).
        } else if (!authConfig) {
          // No request config to replay (unusual) — still notify so the
          // session can tear down.
          void onUnauthorizedCallback();
        }
      }

      // Check if we should retry.
      // Both the error (transient) AND the method (safe/idempotent) must permit
      // it — never auto-retry a non-idempotent POST/PUT/PATCH, to avoid
      // duplicate server-side writes on 5xx / network failures.
      if (config && isRetryableError(error) && isMethodRetryable(config)) {
        // Initialize retry count
        const retryCount = (config as RetryableRequestConfig).__retryCount || 0;

        if (retryCount < MAX_RETRIES) {
          // Update retry count
          (config as RetryableRequestConfig).__retryCount = retryCount + 1;

          // Honor the server's Retry-After header when present (capped),
          // otherwise fall back to exponential backoff.
          const delay = resolveRetryDelay(error, retryCount);

          // Log retry attempt (in development)
          if (import.meta.env.DEV) {
            console.warn(
              `[API] Retrying request (${retryCount + 1}/${MAX_RETRIES}) after ${Math.round(delay)}ms:`,
              config.url
            );
          }

          // Wait before retrying
          await sleep(delay);

          // Retry the request
          return instance.request(config);
        }
      }

      // Transform and reject with ApiError
      return Promise.reject(transformError(error));
    }
  );

  return instance;
}

// ============================================================================
// Singleton Instance
// ============================================================================

/** The configured axios instance */
let apiInstance: AxiosInstance | null = null;

/**
 * Get the configured API client instance.
 *
 * Fails fast when the client has not been configured. `configureApiClient()`
 * (called once from AuthContext's layout effect) installs the token getter and
 * the 401 refresh-and-replay handler. Before that runs — or after
 * `resetApiClient()` tears it down on logout — this accessor previously lazily
 * auto-created a *default* instance with NEITHER a token getter NOR an
 * `onUnauthorized` handler. Every request through it went out WITHOUT an
 * `Authorization` header and its 401 branch was dead (no silent refresh), so an
 * ordering bug leaked unauthenticated requests onto the wire and surfaced only
 * as confusing downstream 401s. Throwing here surfaces the misconfiguration
 * immediately with an actionable message instead.
 *
 * Note: an EXPLICIT empty config (`configureApiClient({})`) is still a valid
 * opt-in to an unauthenticated client — only the never-configured (or
 * post-reset) state is rejected.
 *
 * @throws {Error} when called before `configureApiClient()` or after
 * `resetApiClient()`.
 */
export function getApiClient(): AxiosInstance {
  if (!apiInstance) {
    throw new Error(
      'ppt-web API client used before configureApiClient(): call ' +
        'configureApiClient({ getToken, onUnauthorized }) during app ' +
        'initialization (AuthProvider mounts it in a layout effect) before ' +
        'issuing requests. An unconfigured client would send requests without ' +
        'an Authorization header and silently swallow 401s.'
    );
  }
  return apiInstance;
}

/**
 * Configure the API client with custom options.
 * Should be called once during app initialization, typically in AuthProvider.
 *
 * @param config - Configuration options for the API client
 * @returns The configured axios instance
 *
 * @example
 * ```typescript
 * // In AuthProvider
 * configureApiClient({
 *   getToken: () => localStorage.getItem('accessToken'),
 *   onUnauthorized: () => {
 *     // Redirect to login or refresh token
 *   },
 * });
 * ```
 */
export function configureApiClient(config: ApiClientConfig): AxiosInstance {
  apiInstance = createAxiosInstance(config);
  return apiInstance;
}

/**
 * Reset the API client instance.
 * Useful for testing or when user logs out.
 */
export function resetApiClient(): void {
  apiInstance = null;
  tokenGetter = undefined;
  onUnauthorizedCallback = undefined;
}

// ============================================================================
// Convenience Exports
// ============================================================================

// NOTE: intentionally NO default export.
//
// A default export here (`export default getApiClient()`) would be evaluated
// eagerly at module-load time — i.e. *before* AuthProvider calls
// `configureApiClient()`. Any `import api from './lib/api'` consumer would then
// capture that pre-configuration instance, which lacks the token getter and the
// 401 refresh-and-replay handler, and is orphaned the moment
// `configureApiClient()` swaps `apiInstance` for a freshly configured one.
// Always access the client lazily via `getApiClient()` so every caller sees the
// configured singleton.

/**
 * Type guard to check if an error is an ApiError.
 */
export function isApiError(error: unknown): error is ApiError {
  return error instanceof Error && 'status' in error && 'code' in error && 'isRetryable' in error;
}

/**
 * Extract a user-friendly, translated message from an error.
 *
 * The message is chosen by HTTP status (see `describeError`); raw server text
 * is never returned here because it is untranslated English. Use
 * `describeError` directly when the raw text is wanted as secondary detail.
 */
export function getErrorMessage(error: unknown): string {
  return describeError(error).message;
}

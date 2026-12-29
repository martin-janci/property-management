/**
 * Minimal `fetch`-based query/mutation hooks for the mobile app.
 *
 * Why not `@ppt/api-client`?
 *
 * - The web-side `@ppt/api-client` modules call `fetch` with relative paths
 *   like `/api/v1/outages`. That works under Vite's dev proxy in the browser
 *   but fails on React Native, where every URL must be absolute.
 * - The mobile `AuthContext` already manages the bearer token, and
 *   `config/api.ts::getApiBaseUrl()` returns the correct platform-aware
 *   base URL (`http://10.0.2.2:8080` on Android, `http://localhost:8080`
 *   on iOS, the production URL otherwise).
 *
 * Until the api-client is refactored to accept a base URL, screens use
 * these hooks for direct, typed JSON access against the api-server.
 *
 * Both hooks integrate with TanStack Query so screens get caching,
 * refetch-on-mount, retry, and the standard `{ data, isLoading, error }`
 * surface for free.
 */

import { type UseQueryOptions, useMutation, useQuery } from '@tanstack/react-query';
import * as SecureStore from 'expo-secure-store';
import { getApiBaseUrl } from '../config/api';
import { readTokenPair, resolveTenantId } from '../utils/session';

export { getTenantId };

const ACCESS_TOKEN_KEY = 'ppt_access_token';
const REFRESH_TOKEN_KEY = 'ppt_refresh_token';

/** Read the current bearer token without forcing a re-render. */
async function getAccessToken(): Promise<string | null> {
  try {
    return await SecureStore.getItemAsync(ACCESS_TOKEN_KEY);
  } catch {
    return null;
  }
}

/**
 * A non-2xx HTTP response from the api-server, raised with the response
 * `status` attached so callers can branch on it.
 *
 * `apiRequest` used to throw a bare `Error` carrying only a message, which left
 * screens unable to tell a permanent client error (a 4xx — permission denied,
 * bad payload, gone) from a transient one (a dropped connection or a 5xx). That
 * ambiguity caused the report-fault flow to queue a permanently-rejected create
 * and show a false "saved" confirmation
 * (code-review-mobile-rn-reportfault-perm-4xx-false-saved). The status lets a
 * caller surface a genuine 4xx as a failure instead. `message` is still the
 * server body's `message` (or `HTTP <status>`) so existing `.message`-based
 * handling and tests keep working.
 */
export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

/**
 * Raised (in place of the plain HTTP error) when a 401 could not be recovered
 * because the server rejected the refresh token — the session is dead. The
 * message is the original 401's message so screens render it unchanged.
 */
export class SessionExpiredError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'SessionExpiredError';
  }
}

/**
 * Session-expired channel. `AuthProvider` subscribes and calls `logout()` so an
 * unrecoverable 401 drops the user to the login screen instead of leaving every
 * screen stuck on "HTTP 401". Fired at most once per (single-flighted) refresh.
 */
const sessionExpiredListeners = new Set<() => void>();

/** Subscribe to session expiry. Returns an unsubscribe function. */
export function onSessionExpired(listener: () => void): () => void {
  sessionExpiredListeners.add(listener);
  return () => {
    sessionExpiredListeners.delete(listener);
  };
}

function notifySessionExpired(): void {
  for (const listener of sessionExpiredListeners) {
    try {
      listener();
    } catch (error) {
      console.error('Session-expired listener failed:', error);
    }
  }
}

/**
 * Token-rotated channel. `apiRequest` refreshes the bearer transparently on a
 * 401 and persists it to SecureStore, but in-memory holders of the token
 * (AuthContext state → FeedbackManager, the widget bridge) would otherwise keep
 * the expired one. `AuthProvider` subscribes and pushes the rotated token into
 * its state. Fired once per successful (single-flighted) refresh.
 */
const tokenRefreshedListeners = new Set<(accessToken: string) => void>();

/** Subscribe to access-token rotation. Returns an unsubscribe function. */
export function onAccessTokenRefreshed(listener: (accessToken: string) => void): () => void {
  tokenRefreshedListeners.add(listener);
  return () => {
    tokenRefreshedListeners.delete(listener);
  };
}

function notifyAccessTokenRefreshed(accessToken: string): void {
  for (const listener of tokenRefreshedListeners) {
    try {
      listener(accessToken);
    } catch (error) {
      console.error('Token-refreshed listener failed:', error);
    }
  }
}

/**
 * Outcome of a refresh attempt:
 * - `ok` — a fresh access token was obtained and persisted.
 * - `rejected` — the session is dead: no stored refresh token, or the server
 *   reached a verdict and refused it (4xx / unusable OK body).
 * - `unavailable` — transport failure, 5xx or keystore error. The refresh
 *   token may still be valid, so the session is kept (offline survives).
 */
type RefreshOutcome =
  | { status: 'ok'; accessToken: string }
  | { status: 'rejected' }
  | { status: 'unavailable' };

/**
 * In-flight refresh, shared across concurrent 401s.
 *
 * Several queries can 401 at once when a short-lived access token lapses;
 * without this, each would POST `/auth/refresh` independently, racing to rotate
 * the refresh token (and, since the server one-time-uses it, invalidating one
 * another). Collapsing them onto a single promise means one refresh serves
 * every waiter, then the slot is cleared so the next lapse refreshes again.
 */
let inFlightRefresh: Promise<RefreshOutcome> | null = null;

/**
 * Exchange the stored refresh token for a fresh access token on a 401.
 *
 * On `rejected` the session-expired listeners are notified (once per
 * single-flighted refresh) so `AuthProvider` tears the session down (logout +
 * cache/offline-data clear). Network/5xx failures return `unavailable` and do
 * NOT end the session.
 */
async function refreshAccessToken(): Promise<RefreshOutcome> {
  if (inFlightRefresh) return inFlightRefresh;

  const run = (async (): Promise<RefreshOutcome> => {
    let storedRefreshToken: string | null;
    try {
      storedRefreshToken = await SecureStore.getItemAsync(REFRESH_TOKEN_KEY);
    } catch {
      return { status: 'unavailable' };
    }
    if (!storedRefreshToken) return { status: 'rejected' };

    let response: Response;
    try {
      response = await fetch(`${getApiBaseUrl()}/api/v1/auth/refresh`, {
        method: 'POST',
        headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
        body: JSON.stringify({ refreshToken: storedRefreshToken }),
      });
    } catch {
      // Offline / DNS / timeout — the server reached no verdict.
      return { status: 'unavailable' };
    }

    if (!response.ok) {
      if (response.status >= 500) return { status: 'unavailable' };
      // A 4xx verdict. Guard against a concurrent rotation by AuthContext
      // (cold-start / biometric refresh): if the stored refresh token changed
      // while we were in flight, ours was merely superseded, not revoked.
      try {
        const current = await SecureStore.getItemAsync(REFRESH_TOKEN_KEY);
        if (current && current !== storedRefreshToken) return { status: 'unavailable' };
      } catch {
        return { status: 'unavailable' };
      }
      return { status: 'rejected' };
    }

    const tokens = readTokenPair(await response.json().catch(() => null));
    // OK but unusable body: the server already consumed the one-time refresh
    // token, so the session cannot be recovered (mirrors AuthContext).
    if (!tokens) return { status: 'rejected' };

    try {
      await SecureStore.setItemAsync(ACCESS_TOKEN_KEY, tokens.accessToken);
      await SecureStore.setItemAsync(REFRESH_TOKEN_KEY, tokens.refreshToken);
    } catch {
      return { status: 'unavailable' };
    }
    return { status: 'ok', accessToken: tokens.accessToken };
  })().then((outcome) => {
    if (outcome.status === 'rejected') notifySessionExpired();
    else if (outcome.status === 'ok') notifyAccessTokenRefreshed(outcome.accessToken);
    return outcome;
  });

  inFlightRefresh = run.finally(() => {
    inFlightRefresh = null;
  });
  return inFlightRefresh;
}

/** Pull the tenant id from the current access token, or null if missing. */
async function getTenantId(): Promise<string | null> {
  const token = await getAccessToken();
  if (!token) return null;
  return resolveTenantId(token);
}

interface RequestOptions {
  signal?: AbortSignal;
  headers?: Record<string, string>;
  /**
   * Extra headers computed fresh for EVERY attempt, including the retry after
   * a 401-triggered token refresh. Use it for values the refresh rotates, such
   * as the stored refresh token sent as `X-Refresh-Token`.
   */
  resolveHeaders?: () => Promise<Record<string, string>>;
}

/**
 * Send an authenticated JSON request to the api-server.
 *
 * On a 401 (an expired/invalid access token) the request transparently
 * refreshes the token once and retries, so a lapsed bearer no longer leaves the
 * user stuck on a failed screen. The retry is capped at one attempt
 * (`allowRefresh` guards against a refresh→retry→401 loop), and the refresh
 * itself is single-flighted across concurrent requests (see
 * `refreshAccessToken`). When refresh can't recover the session the original
 * 401's message is surfaced; if the server rejected the refresh token it is
 * thrown as a `SessionExpiredError` and `AuthProvider` is told to log out.
 */
export async function apiRequest<T>(
  path: string,
  init: Omit<RequestInit, 'body'> & { body?: unknown } = {},
  options: RequestOptions = {}
): Promise<T> {
  return requestWithRefresh<T>(path, init, options, true);
}

async function requestWithRefresh<T>(
  path: string,
  init: Omit<RequestInit, 'body'> & { body?: unknown },
  options: RequestOptions,
  allowRefresh: boolean
): Promise<T> {
  const accessToken = await getAccessToken();
  const tenantId = await getTenantId();
  const url = path.startsWith('http') ? path : `${getApiBaseUrl()}${path}`;

  const headers: Record<string, string> = {
    Accept: 'application/json',
    ...(init.body !== undefined ? { 'Content-Type': 'application/json' } : {}),
    ...(accessToken ? { Authorization: `Bearer ${accessToken}` } : {}),
    // Tenant-scoped api-server routes (RlsConnection extractor) require
    // the X-Tenant-ID header. The value comes from the JWT's `tenant_id`
    // claim so requests stay scoped to whichever org the user logged into.
    ...(tenantId ? { 'X-Tenant-ID': tenantId } : {}),
    ...(init.headers as Record<string, string> | undefined),
    ...options.headers,
    ...(options.resolveHeaders ? await options.resolveHeaders() : {}),
  };

  const response = await fetch(url, {
    ...init,
    headers,
    signal: options.signal,
    body: init.body !== undefined ? JSON.stringify(init.body) : undefined,
  });

  // Expired/invalid bearer: refresh once and retry with the fresh token. We
  // skip this when the caller sent no token at all (an anonymous request that
  // legitimately 401s has nothing to refresh) and on the already-retried pass.
  let sessionExpired = false;
  if (response.status === 401 && allowRefresh && accessToken) {
    const outcome = await refreshAccessToken();
    if (outcome.status === 'ok') {
      return requestWithRefresh<T>(path, init, options, false);
    }
    sessionExpired = outcome.status === 'rejected';
  }

  if (!response.ok) {
    let message = `HTTP ${response.status}`;
    try {
      const body = await response.json();
      if (body?.message) message = body.message;
    } catch {
      // body wasn't JSON — fall back to the status code message
    }
    throw sessionExpired
      ? new SessionExpiredError(message)
      : new ApiError(response.status, message);
  }

  // No body to parse: 204, or a bare-status success. Several api-server
  // handlers answer `Ok(StatusCode::OK)` with an empty body (e.g. announcement
  // `/read` and `/acknowledge`); `response.json()` throws on that, which turned
  // a successful write into a reported failure. The optional chaining tolerates
  // minimal `Response` stand-ins that carry no `headers`.
  if (response.status === 204 || response.headers?.get?.('content-length') === '0') {
    return undefined as T;
  }

  // Deliberate trust boundary. `Response.json()` is typed `any`, so without this
  // step the server body would flow into the caller's `T` as an implicit `any`
  // escape. Routing it through `unknown` first makes the cast to `T` explicit
  // and auditable: this wrapper does NOT validate the body against `T` at
  // runtime (see the module header on why it bypasses the validated
  // `@ppt/api-client`). Callers that need runtime validation layer a schema
  // (e.g. zod) on top. The "returns the parsed body verbatim" characterization
  // tests in `useApi.test.ts` pin this no-validation contract.
  const body: unknown = await response.json();
  return body as T;
}

/**
 * GET a JSON endpoint via TanStack Query.
 *
 * Pass a `queryKey` that uniquely identifies the resource (path + params)
 * so the cache can dedupe and invalidate correctly.
 */
export function useApiQuery<T>(
  queryKey: readonly unknown[],
  path: string,
  options?: Omit<UseQueryOptions<T, Error, T, readonly unknown[]>, 'queryKey' | 'queryFn'>
) {
  return useQuery<T, Error>({
    queryKey,
    queryFn: ({ signal }) => apiRequest<T>(path, { method: 'GET' }, { signal }),
    ...options,
  });
}

/**
 * Resolve the current org/tenant id (the JWT `tenant_id` claim) reactively.
 *
 * Some api-server routes need the tenant id as an explicit query param in
 * addition to the `X-Tenant-ID` header — most notably `GET /api/v1/buildings`,
 * whose `ListBuildingsQuery.organization_id` is a required, non-defaulted
 * `Uuid` (the Axum `Query` extractor 400s without it, and `list_buildings`
 * 403s unless it equals the RLS tenant). Screens use this hook to build that
 * `?organization_id=<id>` param and to key the cache on it.
 *
 * Returns `{ tenantId, isLoading }`. `tenantId` is `null` until the token is
 * read (or if the user is unauthenticated / the token lacks the claim).
 */
export function useTenantId(): { tenantId: string | null; isLoading: boolean } {
  const { data, isLoading } = useQuery<string | null, Error>({
    queryKey: ['auth', 'tenant-id'],
    queryFn: () => getTenantId(),
    staleTime: Number.POSITIVE_INFINITY,
  });
  return { tenantId: data ?? null, isLoading };
}

/** POST/PUT/PATCH/DELETE a JSON body via TanStack Mutation. */
export function useApiMutation<TData, TVariables = void>(
  path: string | ((vars: TVariables) => string),
  method: 'POST' | 'PUT' | 'PATCH' | 'DELETE' = 'POST'
) {
  return useMutation<TData, Error, TVariables>({
    mutationFn: (variables) => {
      const resolvedPath = typeof path === 'function' ? path(variables) : path;
      return apiRequest<TData>(resolvedPath, {
        method,
        body: variables as unknown,
      });
    },
  });
}

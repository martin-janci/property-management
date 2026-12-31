/**
 * Regression: the AuthContext single-flight refresh "queue" must actually be
 * invoked AND drained on a 401 from the hand-rolled axios client
 * (getApiClient()). This is the success-path companion to
 * `AuthContext.api-client-unauthorized.test.tsx`, which only covers the
 * refresh-fails → teardown path.
 *
 * The `refresh-queue-never-invoked` code-review finding flagged that
 * `refreshToken()` (the concurrency-safe `isRefreshing`/`refreshPromise`
 * single-flight guard — the "refresh queue") had no production caller, so an
 * expired access token was never silently refreshed and replayed. The fix
 * wires `handleUnauthorized` as `configureApiClient({ onUnauthorized })`, which
 * runs the queued `refreshToken()` and, on success, returns the rotated token
 * so the interceptor replays the failed request.
 *
 * This test proves the full invoke-and-drain pipeline end-to-end:
 *   1. an authed session is seeded,
 *   2. a getApiClient() request returns 401 (token revoked server-side),
 *   3. the wired onUnauthorized handler runs the single-flight refresh, which
 *      resolves a rotated access token,
 *   4. the interceptor replays the ORIGINAL request once with the rotated
 *      token and it succeeds (200),
 *   5. the session stays authenticated and the rotated token is persisted.
 *
 * It fails on code where the refresh queue is never invoked (the 401 would
 * reject straight through, the request would not be replayed, and no rotated
 * token would be persisted).
 */
/// <reference types="vitest/globals" />

import type { AuthApi, RefreshTokenResponse } from '@ppt/api-client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, waitFor } from '@testing-library/react';
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from 'axios';
import { AxiosError } from 'axios';
import type React from 'react';
import { useEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getApiClient, resetApiClient } from '../lib/api';
import { AuthProvider, useAuth } from './AuthContext';

// Mock the api-client boundary so the silent refresh RESOLVES with a rotated
// token pair (i.e. a valid HttpOnly refresh cookie recovers the session).
const refreshTokenSpy = vi.fn<(req: { refreshToken: string }) => Promise<RefreshTokenResponse>>();
const fakeAuthApi: Partial<AuthApi> = {
  refreshToken: refreshTokenSpy as unknown as AuthApi['refreshToken'],
};
vi.mock('@ppt/api-client', async () => {
  const actual = await vi.importActual<typeof import('@ppt/api-client')>('@ppt/api-client');
  return {
    ...actual,
    createAuthApi: vi.fn(() => fakeAuthApi),
    setTokenProvider: vi.fn(),
    clearTokenProvider: vi.fn(),
  };
});

const ACCESS_TOKEN_KEY = 'ppt_access_token';
const USER_KEY = 'ppt_user';
// Opaque (non-JWT) token → treated as non-expired, so init authenticates
// without a cold-boot refresh and the 401 below is what drives the refresh.
const STALE_ACCESS_TOKEN = 'stale-access-token';
const FRESH_ACCESS_TOKEN = 'fresh-access-token';
const FRESH_REFRESH_TOKEN = 'fresh-refresh-token';

function seedAuthedSession() {
  localStorage.setItem(ACCESS_TOKEN_KEY, STALE_ACCESS_TOKEN);
  localStorage.setItem(
    USER_KEY,
    JSON.stringify({ id: 'u-1', email: 'alice@example.com', name: 'Alice' })
  );
}

/**
 * Adapter that 401s the first request (stale token) and returns 200 on the
 * replay. Records the Authorization header seen on each attempt so the test can
 * assert the replay carried the rotated token.
 */
function replayAdapter(seenAuth: (string | undefined)[]): AxiosAdapter {
  let calls = 0;
  return (config: InternalAxiosRequestConfig) => {
    calls += 1;
    const authHeader = config.headers?.Authorization as string | undefined;
    seenAuth.push(authHeader);
    if (calls === 1) {
      const response: AxiosResponse = {
        data: { error: 'UNAUTHORIZED', message: 'expired' },
        status: 401,
        statusText: 'Unauthorized',
        headers: {},
        config,
      };
      return Promise.reject(
        new AxiosError('Unauthorized', 'ERR_BAD_REQUEST', config, null, response)
      );
    }
    return Promise.resolve<AxiosResponse>({
      data: { ok: true },
      status: 200,
      statusText: 'OK',
      headers: {},
      config,
    });
  };
}

function AuthProbe({
  ctxRef,
}: {
  ctxRef: { current: ReturnType<typeof useAuth> | null };
}): React.ReactElement {
  const auth = useAuth();
  useEffect(() => {
    ctxRef.current = auth;
  });
  return <div data-testid="auth-state">{auth.isAuthenticated ? 'authed' : 'anon'}</div>;
}

describe('AuthContext — 401 invokes and drains the refresh queue, then replays', () => {
  beforeEach(() => {
    resetApiClient();
    refreshTokenSpy.mockReset();
    refreshTokenSpy.mockResolvedValue({
      accessToken: FRESH_ACCESS_TOKEN,
      refreshToken: FRESH_REFRESH_TOKEN,
    });
    seedAuthedSession();
  });

  afterEach(() => {
    resetApiClient();
    localStorage.clear();
  });

  it('runs the single-flight refresh and replays the original request with the rotated token', async () => {
    const ctxRef: { current: ReturnType<typeof useAuth> | null } = { current: null };
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 } },
    });

    render(
      <QueryClientProvider client={queryClient}>
        <AuthProvider>
          <AuthProbe ctxRef={ctxRef} />
        </AuthProvider>
      </QueryClientProvider>
    );

    // AuthProvider bootstraps the authed state and runs the effect that wires
    // configureApiClient({ onUnauthorized }).
    await waitFor(() => {
      expect(ctxRef.current?.isAuthenticated).toBe(true);
    });

    const seenAuth: (string | undefined)[] = [];
    const instance = getApiClient();
    instance.defaults.adapter = replayAdapter(seenAuth);

    // The SAME call that hit the 401 resolves — the interceptor awaited the
    // queued refresh and replayed the request once with the rotated token.
    const response = await instance.get('/widgets');
    expect(response.status).toBe(200);

    // The refresh queue was invoked exactly once (single-flight).
    expect(refreshTokenSpy).toHaveBeenCalledTimes(1);

    // Attempt 1 carried the stale token; the replay carried the rotated token.
    expect(seenAuth).toHaveLength(2);
    expect(seenAuth[0]).toBe(`Bearer ${STALE_ACCESS_TOKEN}`);
    expect(seenAuth[1]).toBe(`Bearer ${FRESH_ACCESS_TOKEN}`);

    // Session survives the refresh and the rotated access token is persisted.
    expect(ctxRef.current?.isAuthenticated).toBe(true);
    expect(localStorage.getItem(ACCESS_TOKEN_KEY)).toBe(FRESH_ACCESS_TOKEN);
  });
});

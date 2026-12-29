/**
 * AuthContext — live-session (proactive) token-refresh regression test
 * (code-review-mobile-rn-no-live-session-token-refresh).
 *
 * Before this fix the access token was only ever refreshed:
 *   - on cold-start restore (`initialize()`),
 *   - on biometric unlock (`authenticateWithBiometric()`), and
 *   - reactively, after a request had already come back 401 (`apiRequest`).
 *
 * Nothing refreshed the bearer *during a live, authenticated session*. A token
 * that lapsed while the app sat open (or while it was backgrounded and then
 * resumed) stayed stale until the next request ate a 401 round-trip — and any
 * in-memory holder that does NOT go through `apiRequest`'s 401 retry (the
 * FeedbackManager singleton, the widget bridge) kept shipping the expired
 * bearer in the meantime.
 *
 * `AuthProvider` now proactively refreshes a near-expiry token while the
 * session is live, triggered by the app returning to the foreground
 * (`AppState` → `active`) and by a periodic tick. This suite pins the
 * foreground trigger and fails before the fix (IG3):
 *   1. returning to the foreground with a near-expiry token rotates the bearer
 *      BEFORE any request is made;
 *   2. a still-fresh token is left untouched (no needless refresh);
 *   3. an offline proactive refresh keeps the session (no logout).
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react-native';
import * as SecureStore from 'expo-secure-store';
import type { ReactNode } from 'react';
import { AppState, type AppStateStatus } from 'react-native';

import * as jwt from '../utils/jwt';
import { AuthProvider, useAuth } from './AuthContext';

// Biometric probing in initialize() must resolve deterministically.
jest.mock('expo-local-authentication', () => ({
  hasHardwareAsync: jest.fn(async () => false),
  isEnrolledAsync: jest.fn(async () => false),
  authenticateAsync: jest.fn(async () => ({ success: false })),
}));

// Controllable per test. Default false so the mount-time initialize() restores
// the session WITHOUT a network refresh; each test flips it to true to mark the
// restored token as near-expiry right before exercising the proactive path.
jest.mock('../utils/jwt', () => ({ isJwtExpired: jest.fn(() => false) }));

const ACCESS_TOKEN_KEY = 'ppt_access_token';
const REFRESH_TOKEN_KEY = 'ppt_refresh_token';
const USER_KEY = 'ppt_user';

const getItemAsync = jest.mocked(SecureStore.getItemAsync);
const setItemAsync = jest.mocked(SecureStore.setItemAsync);
const deleteItemAsync = jest.mocked(SecureStore.deleteItemAsync);
const isJwtExpired = jest.mocked(jwt.isJwtExpired);

const storedUser = {
  id: 'u1',
  email: 'owner@example.com',
  firstName: 'Olivia',
  lastName: 'Owner',
  role: 'owner',
};

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient();
  return (
    <QueryClientProvider client={client}>
      <AuthProvider apiBaseUrl="https://api.test.local">{children}</AuthProvider>
    </QueryClientProvider>
  );
}

let originalFetch: typeof globalThis.fetch;
// Capture the AppState 'change' handler AuthProvider registers so the test can
// simulate the app returning to the foreground.
let appStateHandler: ((status: AppStateStatus) => void) | undefined;
let addEventListenerSpy: jest.SpyInstance;

beforeEach(() => {
  originalFetch = globalThis.fetch;
  getItemAsync.mockReset();
  setItemAsync.mockReset();
  deleteItemAsync.mockReset();
  isJwtExpired.mockReset();
  isJwtExpired.mockReturnValue(false);

  appStateHandler = undefined;
  addEventListenerSpy = jest
    .spyOn(AppState, 'addEventListener')
    .mockImplementation((type: string, handler: (status: AppStateStatus) => void) => {
      if (type === 'change') appStateHandler = handler;
      return { remove: jest.fn() } as never;
    });

  // Stateful store so a successful proactive refresh's rotated token is read
  // back by any follow-up.
  const store: Record<string, string | null> = {
    [ACCESS_TOKEN_KEY]: 'restored-access-token',
    [REFRESH_TOKEN_KEY]: 'stored-refresh-token',
    [USER_KEY]: JSON.stringify(storedUser),
  };
  getItemAsync.mockImplementation(async (key: string) => store[key] ?? null);
  setItemAsync.mockImplementation(async (key: string, value: string) => {
    store[key] = value;
  });
  deleteItemAsync.mockImplementation(async (key: string) => {
    store[key] = null;
  });
});

afterEach(() => {
  globalThis.fetch = originalFetch;
  addEventListenerSpy.mockRestore();
});

describe('AuthContext → live-session proactive token refresh', () => {
  it('refreshes a near-expiry token when the app returns to the foreground, before any request', async () => {
    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.isAuthenticated).toBe(true);
    expect(result.current.accessToken).toBe('restored-access-token');

    // AuthProvider must have subscribed to AppState while authenticated.
    expect(appStateHandler).toBeDefined();

    // The live token is now within the proactive-refresh margin, and the
    // server is reachable and rotates the pair.
    isJwtExpired.mockReturnValue(true);
    const fetchMock = jest.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        accessToken: 'rotated-access-token',
        refreshToken: 'rotated-refresh-token',
      }),
    });
    globalThis.fetch = fetchMock as unknown as typeof fetch;

    await act(async () => {
      appStateHandler?.('active');
      // let the async proactive refresh settle
      await Promise.resolve();
      await Promise.resolve();
    });

    await waitFor(() => expect(result.current.accessToken).toBe('rotated-access-token'));
    expect(fetchMock).toHaveBeenCalledWith(
      'https://api.test.local/api/v1/auth/refresh',
      expect.objectContaining({ method: 'POST' })
    );
    // Proactive success persists the rotated pair and never tears the session down.
    expect(setItemAsync).toHaveBeenCalledWith(ACCESS_TOKEN_KEY, 'rotated-access-token');
    expect(deleteItemAsync).not.toHaveBeenCalledWith(ACCESS_TOKEN_KEY);
  });

  it('leaves a still-fresh token untouched on a foreground event (no needless refresh)', async () => {
    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(appStateHandler).toBeDefined();

    // Token is still fresh (isJwtExpired stays false).
    const fetchMock = jest.fn();
    globalThis.fetch = fetchMock as unknown as typeof fetch;

    await act(async () => {
      appStateHandler?.('active');
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(fetchMock).not.toHaveBeenCalled();
    expect(result.current.accessToken).toBe('restored-access-token');
  });

  it('keeps the session when a proactive refresh is offline (no logout)', async () => {
    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(appStateHandler).toBeDefined();

    isJwtExpired.mockReturnValue(true);
    const fetchMock = jest.fn().mockRejectedValue(new TypeError('Network request failed'));
    globalThis.fetch = fetchMock as unknown as typeof fetch;

    await act(async () => {
      appStateHandler?.('active');
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(fetchMock).toHaveBeenCalled();
    // Offline proactive refresh must keep the stale token and must NOT log out.
    expect(result.current.isAuthenticated).toBe(true);
    expect(result.current.accessToken).toBe('restored-access-token');
    expect(deleteItemAsync).not.toHaveBeenCalledWith(ACCESS_TOKEN_KEY);
  });
});

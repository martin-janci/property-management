/**
 * AuthContext — characterization tests for the login / logout / biometric-toggle
 * surface of this churn hotspot.
 *
 * Unlike the sibling suites (offline-refresh, biometric-refresh,
 * updateUser-normalize, auth-feedback) which each pin one subtle bug-fix
 * contract, this suite pins the *currently shipped* behaviour of the parts of
 * `AuthProvider` that had no direct coverage:
 *
 *   - `login()`     — stores the token pair + user, clears local data and the
 *                     query cache, remembers (or clears) the tenant id, and
 *                     flips state to authenticated; a non-OK response throws the
 *                     server message and leaves the session logged out.
 *   - `logout()`    — deletes all four SecureStore keys, clears local data, and
 *                     flips state to logged out.
 *   - `enableBiometric()` / `disableBiometric()` — gate on availability, persist
 *                     the flag, and reflect it in state.
 *
 * These are characterization tests: they encode behaviour as-is so a future
 * refactor of this hotspot (the stated goal of the task that added this file)
 * can be shown to be behaviour-preserving. They are NOT bug-fix regression
 * guards — if the intended behaviour changes, update the expectations here.
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react-native';
import * as LocalAuthentication from 'expo-local-authentication';
import * as SecureStore from 'expo-secure-store';
import type { ReactNode } from 'react';

import { apiRequest } from '../hooks/useApi';
import { resetLocalData } from '../services/resetLocalData';
import { AuthProvider, useAuth } from './AuthContext';

// Deterministic biometric probing. Defaults to "no hardware" so the mount-time
// initialize() settles quickly; tests that exercise the biometric toggles flip
// these before rendering.
jest.mock('expo-local-authentication', () => ({
  hasHardwareAsync: jest.fn(async () => false),
  isEnrolledAsync: jest.fn(async () => false),
  authenticateAsync: jest.fn(async () => ({ success: false })),
}));

// Treat any stored token as fresh and decode to empty claims so login() takes
// the embedded-user branch of buildSessionUser() and no network refresh fires
// from initialize().
jest.mock('../utils/jwt', () => ({
  isJwtExpired: () => false,
  decodeJwtPayload: () => ({}),
  extractTenantId: () => null,
}));

// resetLocalData() purges AsyncStorage + NFC SecureStore credentials. We assert
// AuthProvider *calls* it on a session change, but stub the body so the test
// stays focused on AuthContext and the logout key-deletion assertions aren't
// muddied by resetLocalData's own SecureStore writes.
jest.mock('../services/resetLocalData', () => ({
  resetLocalData: jest.fn(async () => {}),
}));

const ACCESS_TOKEN_KEY = 'ppt_access_token';
const REFRESH_TOKEN_KEY = 'ppt_refresh_token';
const USER_KEY = 'ppt_user';
const BIOMETRIC_ENABLED_KEY = 'ppt_biometric_enabled';
const TENANT_ID_KEY = 'ppt_tenant_id';

const getItemAsync = jest.mocked(SecureStore.getItemAsync);
const setItemAsync = jest.mocked(SecureStore.setItemAsync);
const deleteItemAsync = jest.mocked(SecureStore.deleteItemAsync);
const hasHardwareAsync = jest.mocked(LocalAuthentication.hasHardwareAsync);
const isEnrolledAsync = jest.mocked(LocalAuthentication.isEnrolledAsync);
const authenticateAsync = jest.mocked(LocalAuthentication.authenticateAsync);
const resetLocalDataMock = jest.mocked(resetLocalData);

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

beforeEach(() => {
  originalFetch = globalThis.fetch;
  getItemAsync.mockReset();
  setItemAsync.mockReset();
  deleteItemAsync.mockReset();
  hasHardwareAsync.mockReset();
  isEnrolledAsync.mockReset();
  authenticateAsync.mockReset();
  resetLocalDataMock.mockClear();

  // Logged-out cold start by default: nothing in SecureStore.
  getItemAsync.mockResolvedValue(null);
  setItemAsync.mockResolvedValue(undefined);
  deleteItemAsync.mockResolvedValue(undefined);
  hasHardwareAsync.mockResolvedValue(false);
  isEnrolledAsync.mockResolvedValue(false);
  authenticateAsync.mockResolvedValue({ success: false } as never);
});

afterEach(() => {
  globalThis.fetch = originalFetch;
});

describe('AuthContext → login()', () => {
  it('stores the token pair + user, clears local data/cache, remembers the tenant, and authenticates', async () => {
    const fetchMock = jest.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        accessToken: 'new-access-token',
        refreshToken: 'new-refresh-token',
        user: {
          id: 'u1',
          email: 'owner@example.com',
          firstName: 'Olivia',
          lastName: 'Owner',
          role: 'owner',
          organizationId: 'org-1',
          organizationName: 'Acme',
        },
        tenants: [{ tenantId: 'tenant-1', tenantName: 'Acme', role: 'owner' }],
      }),
    });
    globalThis.fetch = fetchMock as unknown as typeof fetch;

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.isAuthenticated).toBe(false);

    await act(async () => {
      await result.current.login('owner@example.com', 'hunter2');
    });

    // Posts to the login endpoint with the credentials.
    expect(fetchMock).toHaveBeenCalledWith(
      'https://api.test.local/api/v1/auth/login',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ email: 'owner@example.com', password: 'hunter2' }),
      })
    );

    // Persists the rotated token pair and the derived user.
    expect(setItemAsync).toHaveBeenCalledWith(ACCESS_TOKEN_KEY, 'new-access-token');
    expect(setItemAsync).toHaveBeenCalledWith(REFRESH_TOKEN_KEY, 'new-refresh-token');
    expect(setItemAsync.mock.calls.some(([key]) => key === USER_KEY)).toBe(true);

    // Remembers the active organisation for X-Tenant-ID.
    expect(setItemAsync).toHaveBeenCalledWith(TENANT_ID_KEY, 'tenant-1');

    // A fresh session must not inherit a prior org's local data.
    expect(resetLocalDataMock).toHaveBeenCalled();

    // State reflects the signed-in session.
    expect(result.current.isAuthenticated).toBe(true);
    expect(result.current.accessToken).toBe('new-access-token');
    expect(result.current.user).toMatchObject({ id: 'u1', role: 'owner' });
  });

  it('clears the remembered tenant id when the login response carries no tenant', async () => {
    const fetchMock = jest.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        accessToken: 'new-access-token',
        refreshToken: 'new-refresh-token',
        user: {
          id: 'u1',
          email: 'owner@example.com',
          firstName: 'O',
          lastName: 'O',
          role: 'owner',
        },
      }),
    });
    globalThis.fetch = fetchMock as unknown as typeof fetch;

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    await act(async () => {
      await result.current.login('owner@example.com', 'hunter2');
    });

    // No tenant in the response → the stale tenant id is removed, not left behind.
    expect(deleteItemAsync).toHaveBeenCalledWith(TENANT_ID_KEY);
    expect(setItemAsync).not.toHaveBeenCalledWith(TENANT_ID_KEY, expect.anything());
    expect(result.current.isAuthenticated).toBe(true);
  });

  it('throws the server message and stays logged out on a non-OK response', async () => {
    const fetchMock = jest.fn().mockResolvedValue({
      ok: false,
      json: async () => ({ message: 'Invalid credentials' }),
    });
    globalThis.fetch = fetchMock as unknown as typeof fetch;

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    await expect(
      act(async () => {
        await result.current.login('owner@example.com', 'wrong');
      })
    ).rejects.toThrow('Invalid credentials');

    // The failed attempt leaves the session logged out and not stuck loading.
    expect(result.current.isAuthenticated).toBe(false);
    expect(result.current.isLoading).toBe(false);
    expect(setItemAsync).not.toHaveBeenCalledWith(ACCESS_TOKEN_KEY, expect.anything());
  });
});

describe('AuthContext → logout()', () => {
  it('deletes every session key, clears local data, and flips state to logged out', async () => {
    // Start from a restored session so there is something to tear down.
    getItemAsync.mockImplementation(async (key: string) => {
      if (key === ACCESS_TOKEN_KEY) return 'restored-access-token';
      if (key === USER_KEY) return JSON.stringify(storedUser);
      return null;
    });

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.isAuthenticated).toBe(true);

    await act(async () => {
      await result.current.logout();
    });

    expect(deleteItemAsync).toHaveBeenCalledWith(ACCESS_TOKEN_KEY);
    expect(deleteItemAsync).toHaveBeenCalledWith(REFRESH_TOKEN_KEY);
    expect(deleteItemAsync).toHaveBeenCalledWith(USER_KEY);
    expect(deleteItemAsync).toHaveBeenCalledWith(TENANT_ID_KEY);
    expect(resetLocalDataMock).toHaveBeenCalled();

    expect(result.current.isAuthenticated).toBe(false);
    expect(result.current.user).toBeNull();
    expect(result.current.accessToken).toBeNull();
  });
});

describe('AuthContext → session expiry from apiRequest', () => {
  it('logs out when a 401 cannot be recovered because the refresh token is gone/rejected', async () => {
    getItemAsync.mockImplementation(async (key: string) => {
      if (key === ACCESS_TOKEN_KEY) return 'restored-access-token';
      if (key === USER_KEY) return JSON.stringify(storedUser);
      return null; // no refresh token -> unrecoverable
    });
    globalThis.fetch = jest.fn(async () => ({
      ok: false,
      status: 401,
      json: async () => ({ message: 'Unauthorized' }),
    })) as unknown as typeof fetch;

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.isAuthenticated).toBe(true);

    await act(async () => {
      await apiRequest('/api/v1/me').catch(() => undefined);
    });

    await waitFor(() => expect(result.current.isAuthenticated).toBe(false));
    expect(deleteItemAsync).toHaveBeenCalledWith(ACCESS_TOKEN_KEY);
    expect(resetLocalDataMock).toHaveBeenCalled();
  });
});

describe('AuthContext → biometric enable/disable', () => {
  it('reports biometric availability from the hardware + enrolment probe', async () => {
    hasHardwareAsync.mockResolvedValue(true);
    isEnrolledAsync.mockResolvedValue(true);

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    expect(result.current.biometricAvailable).toBe(true);
  });

  it('refuses to enable biometric when it is unavailable', async () => {
    // Default mocks: no hardware → biometricAvailable false.
    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.biometricAvailable).toBe(false);

    let enabled: boolean | undefined;
    await act(async () => {
      enabled = await result.current.enableBiometric();
    });

    expect(enabled).toBe(false);
    expect(result.current.biometricEnabled).toBe(false);
    // Never prompts or persists the flag when unavailable.
    expect(authenticateAsync).not.toHaveBeenCalled();
    expect(setItemAsync).not.toHaveBeenCalledWith(BIOMETRIC_ENABLED_KEY, expect.anything());
  });

  it('persists the flag and reflects it in state when the enable prompt succeeds', async () => {
    hasHardwareAsync.mockResolvedValue(true);
    isEnrolledAsync.mockResolvedValue(true);
    authenticateAsync.mockResolvedValue({ success: true } as never);

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    let enabled: boolean | undefined;
    await act(async () => {
      enabled = await result.current.enableBiometric();
    });

    expect(enabled).toBe(true);
    expect(setItemAsync).toHaveBeenCalledWith(BIOMETRIC_ENABLED_KEY, 'true');
    expect(result.current.biometricEnabled).toBe(true);
  });

  it('returns false and does not persist when the enable prompt is cancelled', async () => {
    hasHardwareAsync.mockResolvedValue(true);
    isEnrolledAsync.mockResolvedValue(true);
    authenticateAsync.mockResolvedValue({ success: false } as never);

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    let enabled: boolean | undefined;
    await act(async () => {
      enabled = await result.current.enableBiometric();
    });

    expect(enabled).toBe(false);
    expect(result.current.biometricEnabled).toBe(false);
    expect(setItemAsync).not.toHaveBeenCalledWith(BIOMETRIC_ENABLED_KEY, expect.anything());
  });

  it('clears the flag in storage and state on disableBiometric()', async () => {
    // Restore a session that already had biometric enabled.
    hasHardwareAsync.mockResolvedValue(true);
    isEnrolledAsync.mockResolvedValue(true);
    getItemAsync.mockImplementation(async (key: string) => {
      if (key === ACCESS_TOKEN_KEY) return 'restored-access-token';
      if (key === USER_KEY) return JSON.stringify(storedUser);
      if (key === BIOMETRIC_ENABLED_KEY) return 'true';
      return null;
    });

    const { result } = await renderHook(() => useAuth(), { wrapper });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(result.current.biometricEnabled).toBe(true);

    await act(async () => {
      await result.current.disableBiometric();
    });

    expect(deleteItemAsync).toHaveBeenCalledWith(BIOMETRIC_ENABLED_KEY);
    expect(result.current.biometricEnabled).toBe(false);
  });
});

/**
 * Regression (code-review-ppt-web-core-raw-fetch-bypasses-jwt-interceptor):
 * `useBuildingUnits` must route through the shared axios client so the JWT
 * request interceptor stamps the Authorization header.
 *
 * Before the fix the hook issued a raw `fetch('/api/v1/units?…')`, which never
 * touched the axios interceptor in lib/api.ts — so the request went out with NO
 * bearer token and 401'd for real signed-in users, silently leaving the
 * building-units dropdown (that feeds person-months) empty. This test seeds a
 * token provider on the configured client, captures the outbound request via a
 * recording adapter, and asserts it carried `Authorization: Bearer <token>` and
 * hit the building's units endpoint. It fails on the raw-fetch version
 * (no header) and passes once the hook uses getApiClient().
 */
/// <reference types="vitest/globals" />

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook, waitFor } from '@testing-library/react';
import type { AxiosAdapter, AxiosResponse } from 'axios';
import { AxiosHeaders } from 'axios';
import type React from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { configureApiClient, resetApiClient } from '../../lib/api';
import { useBuildingUnits } from './person-months';

const ACCESS_TOKEN = 'access-token-abc123';

/** Adapter that records each request and returns a canned units payload. */
function recordingAdapter(): {
  adapter: AxiosAdapter;
  requests: () => Array<{ auth: string | undefined; url?: string; params: unknown }>;
} {
  const seen: Array<{ auth: string | undefined; url?: string; params: unknown }> = [];
  const adapter: AxiosAdapter = (config) => {
    const headers = AxiosHeaders.from(config.headers);
    seen.push({
      auth: headers.get('Authorization') as string | undefined,
      url: config.url,
      params: config.params,
    });
    const response: AxiosResponse = {
      data: {
        units: [{ id: 'unit-1', building_id: 'building-1', designation: 'A/1', floor: 1 }],
        total: 1,
        offset: 0,
        limit: 100,
      },
      status: 200,
      statusText: 'OK',
      headers: {},
      config,
    };
    return Promise.resolve(response);
  };
  return { adapter, requests: () => seen };
}

function wrapper(queryClient: QueryClient) {
  return function Wrapper({ children }: { children: React.ReactNode }) {
    return <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>;
  };
}

describe('useBuildingUnits — routes through the JWT-injecting axios client', () => {
  beforeEach(() => {
    resetApiClient();
  });

  afterEach(() => {
    resetApiClient();
  });

  it('sends the Authorization header to /buildings/{id}/units', async () => {
    // Configure the shared client exactly as AuthProvider does at runtime.
    const instance = configureApiClient({ getToken: () => ACCESS_TOKEN });
    const { adapter, requests } = recordingAdapter();
    instance.defaults.adapter = adapter;

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 } },
    });

    const { result } = renderHook(() => useBuildingUnits('building-1'), {
      wrapper: wrapper(queryClient),
    });

    await waitFor(() => {
      expect(result.current.isLoading).toBe(false);
    });

    // The hook mapped the wire payload to the UI shape.
    expect(result.current.units).toEqual([{ id: 'unit-1', designation: 'A/1' }]);

    // Core assertions: the request carried the bearer token (proving it went
    // through the axios interceptor, not a raw fetch) and targeted the
    // building-scoped units endpoint (there is no org-wide `/units` route).
    const reqs = requests();
    expect(reqs).toHaveLength(1);
    expect(reqs[0].auth).toBe(`Bearer ${ACCESS_TOKEN}`);
    expect(reqs[0].url).toBe('/buildings/building-1/units');
    expect(reqs[0].params).toMatchObject({ offset: 0, limit: 100 });
  });
});

/**
 * Regression (code-review-ppt-web-core-person-months-units-swallow):
 * `useBuildingUnits` must surface the query's error branch, not swallow it.
 *
 * Before the fix the hook destructured only `{ data, isLoading }` and returned
 * `{ units: data ?? [], isLoading }`. On a failed `/units` fetch the caller
 * therefore saw `units: []` with `isLoading: false` and NO error signal —
 * indistinguishable from a building that genuinely has no units, so the
 * person-months unit list rendered empty with no error/retry. This test drives
 * the query into its error state and asserts the hook reports `isError: true`
 * (and still exposes `error`/`refetch`). It fails on the swallowing version
 * (`isError` is `undefined`) and passes once the hook returns the error branch.
 */
function failingAdapter(): AxiosAdapter {
  return () => Promise.reject(new Error('boom: /units 500'));
}

describe('useBuildingUnits — surfaces the query error instead of swallowing it', () => {
  beforeEach(() => {
    resetApiClient();
  });

  afterEach(() => {
    resetApiClient();
  });

  it('reports isError (not an indistinguishable empty list) when /units fails', async () => {
    const instance = configureApiClient({ getToken: () => ACCESS_TOKEN });
    instance.defaults.adapter = failingAdapter();

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 } },
    });

    const { result } = renderHook(() => useBuildingUnits('building-1'), {
      wrapper: wrapper(queryClient),
    });

    await waitFor(() => {
      expect(result.current.isLoading).toBe(false);
    });

    // The swallow bug: without surfacing the error branch this is `undefined`
    // and the caller cannot tell "no units" from "units failed to load".
    expect(result.current.isError).toBe(true);
    expect(result.current.error).toBeInstanceOf(Error);
    expect(result.current.units).toEqual([]);
    // The retry affordance the ErrorState wiring depends on.
    expect(typeof result.current.refetch).toBe('function');
  });
});

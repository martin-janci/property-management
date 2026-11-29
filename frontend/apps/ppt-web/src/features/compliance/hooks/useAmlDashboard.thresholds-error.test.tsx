/// <reference types="vitest/globals" />
/**
 * useAmlDashboard — thresholds query error must be surfaced, not swallowed.
 *
 * Regression for "AML threshold UI swallows errors": the hook destructured only
 * `data` from `useAmlThresholds()`, dropping the query's `error` on the floor.
 * When the thresholds request failed, `thresholds` became `null`,
 * `AmlThresholdsSection` rendered `null`, and the user got no feedback at all —
 * the section silently vanished. The assessments query already surfaced its
 * error via `assessmentsError`; thresholds did not.
 *
 * This test drives the hook with a failing thresholds query and asserts the
 * error is exposed on the hook result. It fails on the pre-fix version (where
 * `thresholdsError` is undefined) and passes once the error is captured and
 * returned.
 */
import { renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ToastProvider } from '../../../components';
import { useAmlDashboard } from './useAmlDashboard';

const thresholdsError = new Error('threshold boom');

vi.mock('@ppt/api-client', () => ({
  useAmlAssessments: vi.fn(() => ({
    data: { assessments: [] },
    isLoading: false,
    error: null,
  })),
  // The thresholds query failed — error present, data undefined.
  useAmlThresholds: vi.fn(() => ({ data: undefined, error: thresholdsError })),
  useCountryRisks: vi.fn(() => ({ data: undefined })),
  useInitiateEdd: vi.fn(() => ({ mutate: vi.fn(), isPending: false })),
  useReviewAmlAssessment: vi.fn(() => ({ mutate: vi.fn(), isPending: false })),
}));

function wrapper({ children }: { children: ReactNode }) {
  return <ToastProvider>{children}</ToastProvider>;
}

describe('useAmlDashboard thresholds error surfacing', () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  it('surfaces the thresholds query error instead of swallowing it', () => {
    const { result } = renderHook(() => useAmlDashboard(), { wrapper });

    expect(result.current.thresholds).toBeNull();
    expect(result.current.thresholdsError).toBe(thresholdsError);
  });
});

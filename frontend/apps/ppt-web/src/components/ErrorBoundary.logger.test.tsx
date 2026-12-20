/**
 * Regression coverage: the global ErrorBoundary must route its diagnostic
 * logging through the DEV-gated `lib/logger` wrapper, not a raw `console.error`.
 *
 * Before the fix, `componentDidCatch` called `console.error('ErrorBoundary
 * caught an error:', error)` (and the component-stack / clipboard-failure
 * variants) unconditionally, so in a production build the full Error object —
 * which can carry internal server/DB/stack detail — was written straight to
 * end-user devtools, bypassing the UI-side DEV gate. Routing through
 * `logError` makes Vite dead-code-eliminate the call from production bundles.
 *
 * This test pins the contract at the boundary's logging seam so a future raw
 * `console.*` in `componentDidCatch` (or a dropped import) regresses the suite.
 */
/// <reference types="vitest/globals" />

import { render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { logError } from '../lib/logger';
import { ErrorBoundary } from './ErrorBoundary';

// Route diagnostics through a spyable logger so we can assert the boundary
// uses the DEV-gated wrapper rather than a raw console.error.
vi.mock('../lib/logger', () => ({
  logError: vi.fn(),
  logWarn: vi.fn(),
}));

const RAW_SECRET = 'internal db constraint ppt_users_pkey violated at pool#3';

/** A child that always throws during render with a detail-bearing message. */
function Boom(): never {
  throw new Error(RAW_SECRET);
}

// React logs caught render errors to console.error directly; silence that so
// the expected-failure render does not spam the reporter and so this test
// observes only how the boundary itself logs.
beforeEach(() => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe('ErrorBoundary diagnostic logging', () => {
  it('routes the caught error through the DEV-gated logger', () => {
    render(
      <ErrorBoundary>
        <Boom />
      </ErrorBoundary>
    );

    // componentDidCatch must hand the full Error to logError, not console.error.
    expect(logError).toHaveBeenCalledWith(
      'ErrorBoundary caught an error:',
      expect.objectContaining({ message: RAW_SECRET })
    );
    // The component stack is logged through the same gated wrapper.
    expect(logError).toHaveBeenCalledWith('Component stack:', expect.anything());
  });
});

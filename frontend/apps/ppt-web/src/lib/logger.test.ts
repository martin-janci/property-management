/// <reference types="vitest/globals" />
/**
 * Regression coverage: the shared diagnostic logger must NOT leak to the browser
 * console in a production build.
 *
 * Feature code (compliance/emergency/settings pages, the OCR ReadingForm, …)
 * previously called `console.error(...)` directly in committed handlers, so the
 * diagnostics — including, in the advanced-notification settings page, the raw
 * update payload — fired in every production bundle. Routing them through
 * `logError` / `logWarn` gates the calls behind `import.meta.env.DEV` so they
 * surface only in development. This test pins that contract so a future raw
 * `console.*` (or a dropped gate) regresses the suite instead of shipping noise
 * to end users.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { logError, logWarn } from './logger';

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
});

describe('diagnostic logger console gating', () => {
  it('does not write to the console in a production build', () => {
    vi.stubEnv('DEV', false);
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});

    logError('Failed to do the thing', { payload: 'sensitive' });
    logWarn('heads up', 42);

    expect(error).not.toHaveBeenCalled();
    expect(warn).not.toHaveBeenCalled();
  });

  it('forwards diagnostics to the console in a development build', () => {
    vi.stubEnv('DEV', true);
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});

    logError('Failed to do the thing', { id: 1 });
    logWarn('heads up');

    expect(error).toHaveBeenCalledWith('Failed to do the thing', { id: 1 });
    expect(warn).toHaveBeenCalledWith('heads up');
  });
});

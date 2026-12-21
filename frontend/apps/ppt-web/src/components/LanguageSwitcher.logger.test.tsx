/**
 * Regression coverage: LanguageSwitcher must route its diagnostic logging for a
 * rejected `changeLanguage()` through the DEV-gated `lib/logger` wrapper, not a
 * raw `console.error`.
 *
 * Before the fix, the `.catch` handler called `console.error('Failed to change
 * language:', error)` unconditionally, so in a production build the rejection
 * reason — which can carry internal resource-load / storage detail — was written
 * straight to end-user devtools, bypassing the UI-side DEV gate that
 * `lib/logger` exists to enforce (same convention PR #4218 swept across ppt-web
 * and PR #4240 applied to ErrorBoundary). Routing through `logError` makes Vite
 * dead-code-eliminate the call from production bundles.
 *
 * This test pins the contract at the switcher's logging seam so a future raw
 * `console.*` in the catch handler (or a dropped import) regresses the suite.
 */
/// <reference types="vitest/globals" />

import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { logError } from '../lib/logger';
import { LanguageSwitcher } from './LanguageSwitcher';

// Route diagnostics through a spyable logger so we can assert the switcher uses
// the DEV-gated wrapper rather than a raw console.error.
vi.mock('../lib/logger', () => ({
  logError: vi.fn(),
  logWarn: vi.fn(),
}));

const changeLanguage = vi.fn();

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    i18n: {
      language: 'en',
      changeLanguage,
    },
    t: (key: string) => (key === 'aria.selectLanguage' ? 'Select language' : key),
  }),
}));

vi.mock('../i18n', () => ({
  locales: ['en', 'sk'],
  localeNames: { en: 'English', sk: 'Slovak' },
  localeFlags: { en: '', sk: '' },
}));

describe('LanguageSwitcher diagnostic logging', () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  it('routes a rejected changeLanguage through the DEV-gated logger', async () => {
    const reason = new Error('locale load failed');
    // Created lazily at call time so the component's .catch attaches in the
    // same microtask as the rejection.
    changeLanguage.mockImplementation(() => Promise.reject(reason));

    const user = userEvent.setup();
    render(<LanguageSwitcher />);

    await user.selectOptions(screen.getByRole('combobox'), 'sk');

    // Flush the microtask queue so the rejection (and its .catch) settles.
    await Promise.resolve();
    await Promise.resolve();

    expect(changeLanguage).toHaveBeenCalledWith('sk');
    // The handler must hand the rejection reason to logError, not console.error.
    expect(logError).toHaveBeenCalledWith('Failed to change language:', reason);
  });
});

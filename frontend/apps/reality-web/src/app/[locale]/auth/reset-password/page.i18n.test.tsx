/**
 * Regression test for the auth error-message i18n bypass
 * (code-review-reality-web-auth-error-message-bypass).
 *
 * Before the fix, the reset-password page rendered `AuthApiError.message`
 * (developer-facing English) directly, so cs/de/hu/pl/sk visitors saw English
 * error copy. It must now route the error through `useAuthErrorMessage`, which
 * maps the error onto the localized `authError.*` catalog. Under the global
 * next-intl mock (src/test/setup.tsx) a translated message renders as its key,
 * so the raw English dev copy must not appear.
 */
/// <reference types="vitest/globals" />

import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

// The page reads `?token=` from `next/navigation`'s useSearchParams; provide a
// token so the form (not the "invalid link" screen) renders.
vi.mock('next/navigation', () => ({
  useSearchParams: () => new URLSearchParams('?token=reset-token-123'),
}));

vi.mock('@/lib/auth-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/auth-api')>();
  return { ...actual, confirmPasswordReset: vi.fn() };
});

import ResetPasswordPage from './page';

describe('reset-password page error i18n', () => {
  it('shows a translated error, not raw English dev copy, when confirm fails', async () => {
    const { AuthApiError, confirmPasswordReset } = await import('@/lib/auth-api');
    vi.mocked(confirmPasswordReset).mockRejectedValueOnce(
      new AuthApiError('Reset token expired or malformed', 400)
    );

    render(<ResetPasswordPage />);
    const passwords = Array.from(
      document.querySelectorAll('input[type="password"]')
    ) as HTMLInputElement[];
    for (const p of passwords) fireEvent.change(p, { target: { value: 'hunter2hunter2' } });
    fireEvent.submit(passwords[0].closest('form') as HTMLElement);

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('errorRequestFailed');
    expect(alert).not.toHaveTextContent('malformed');
  });
});

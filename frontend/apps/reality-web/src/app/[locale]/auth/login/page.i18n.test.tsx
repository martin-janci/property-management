/**
 * Regression test for the auth error-message i18n bypass
 * (code-review-reality-web-auth-error-message-bypass).
 *
 * Before the fix, the login page rendered `AuthApiError.message`
 * (developer-facing English) directly for any non-401 API error, so
 * cs/de/hu/pl/sk visitors saw English error copy. It must now route the error
 * through `useAuthErrorMessage`, which maps the error onto the localized
 * `authError.*` catalog. Under the global next-intl mock (src/test/setup.tsx)
 * a translated message renders as its key, so the raw English dev copy must
 * not appear. The 401 "incorrect credentials" case is handled separately and
 * is left untouched.
 */
/// <reference types="vitest/globals" />

import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/auth-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/auth-api')>();
  return { ...actual, login: vi.fn() };
});

vi.mock('@/lib/auth-context', () => ({
  useAuth: () => ({ refreshSession: vi.fn().mockResolvedValue(undefined) }),
}));

import LoginPage from './page';

describe('login page error i18n', () => {
  it('shows a translated error, not raw English dev copy, on a server error', async () => {
    const { AuthApiError, login } = await import('@/lib/auth-api');
    vi.mocked(login).mockRejectedValueOnce(
      new AuthApiError('Internal server error: upstream timeout', 500)
    );

    render(<LoginPage />);
    fireEvent.change(screen.getByLabelText('emailLabel'), {
      target: { value: 'user@example.com' },
    });
    fireEvent.change(screen.getByLabelText('passwordLabel'), {
      target: { value: 'hunter2hunter2' },
    });
    fireEvent.submit(screen.getByRole('button', { name: 'submit' }).closest('form') as HTMLElement);

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('errorRequestFailed');
    expect(alert).not.toHaveTextContent('upstream timeout');
  });
});

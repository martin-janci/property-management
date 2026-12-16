/**
 * Regression test for the auth error-message i18n bypass
 * (code-review-reality-web-auth-error-message-bypass).
 *
 * Before the fix, the forgot-password page rendered `AuthApiError.message`
 * (developer-facing English — most visibly the NOT_IMPLEMENTED "contact
 * support" copy) directly, so cs/de/hu/pl/sk visitors saw English error copy.
 * It must now route the error through `useAuthErrorMessage`, which maps the
 * error `code` onto the localized `authError.*` catalog. Under the global
 * next-intl mock (src/test/setup.tsx) a translated message renders as its key,
 * so the raw English dev copy must not appear.
 */
/// <reference types="vitest/globals" />

import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/auth-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/auth-api')>();
  return { ...actual, requestPasswordReset: vi.fn() };
});

import ForgotPasswordPage from './page';

describe('forgot-password page error i18n', () => {
  it('shows a translated error, not raw English dev copy, on NOT_IMPLEMENTED', async () => {
    const { AuthApiError, requestPasswordReset } = await import('@/lib/auth-api');
    vi.mocked(requestPasswordReset).mockRejectedValueOnce(
      new AuthApiError(
        'Password reset from the portal is not available yet. Please contact support.',
        501,
        'NOT_IMPLEMENTED'
      )
    );

    render(<ForgotPasswordPage />);
    fireEvent.change(screen.getByRole('textbox'), {
      target: { value: 'user@example.com' },
    });
    fireEvent.submit(screen.getByRole('button').closest('form') as HTMLElement);

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('errorNotImplemented');
    expect(alert).not.toHaveTextContent('contact support');
  });

  // The per-IP throttle answers 429 without sending any mail: the page must
  // show the translated "too many attempts" error, not the "check your inbox"
  // confirmation it uses for other 4xx answers.
  it('surfaces a translated error on 429 instead of the confirmation screen', async () => {
    const { AuthApiError, requestPasswordReset } = await import('@/lib/auth-api');
    vi.mocked(requestPasswordReset).mockRejectedValueOnce(
      new AuthApiError('Request failed with status 429', 429)
    );

    render(<ForgotPasswordPage />);
    fireEvent.change(screen.getByRole('textbox'), {
      target: { value: 'user@example.com' },
    });
    fireEvent.submit(screen.getByRole('button').closest('form') as HTMLElement);

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('errorTooManyAttempts');
    expect(screen.queryByText('checkInbox')).not.toBeInTheDocument();
  });
});

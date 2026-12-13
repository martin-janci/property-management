/**
 * Regression test for the auth error-message i18n bypass
 * (code-review-reality-web-auth-error-message-bypass).
 *
 * Before the fix, the register page rendered `AuthApiError.message`
 * (developer-facing English) directly for any non-409 API error, so
 * cs/de/hu/pl/sk visitors saw English error copy. It must now route the error
 * through `useAuthErrorMessage`, which maps the error onto the localized
 * `authError.*` catalog. Under the global next-intl mock (src/test/setup.tsx)
 * a translated message renders as its key, so the raw English dev copy must
 * not appear. The 409 "email taken" field error is handled separately and is
 * left untouched.
 */
/// <reference types="vitest/globals" />

import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

// The register page uses `t.rich('termsLabel', …)` for the terms checkbox
// label; the global next-intl mock (src/test/setup.tsx) only provides a plain
// `t(key)`. Extend it here with a `.rich` that echoes the key so the page
// renders under the mock.
vi.mock('next-intl', () => {
  const t = Object.assign((key: string) => key, {
    rich: (key: string) => key,
  });
  return {
    useTranslations: () => t,
    useLocale: () => 'en',
    useMessages: () => ({}),
    NextIntlClientProvider: ({ children }: { children: React.ReactNode }) => children,
  };
});

vi.mock('@/lib/auth-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/auth-api')>();
  return { ...actual, register: vi.fn() };
});

import RegisterPage from './page';

function fillValidForm() {
  const [name, email] = screen.getAllByRole('textbox') as HTMLInputElement[];
  fireEvent.change(name, { target: { value: 'Jane Doe' } });
  fireEvent.change(email, { target: { value: 'jane@example.com' } });
  const passwords = Array.from(
    document.querySelectorAll('input[type="password"]')
  ) as HTMLInputElement[];
  for (const p of passwords) fireEvent.change(p, { target: { value: 'hunter2hunter2' } });
  const terms = document.querySelector('input[type="checkbox"]') as HTMLInputElement;
  fireEvent.click(terms);
}

describe('register page error i18n', () => {
  it('shows a translated error, not raw English dev copy, on a server error', async () => {
    const { AuthApiError, register } = await import('@/lib/auth-api');
    vi.mocked(register).mockRejectedValueOnce(
      new AuthApiError('Internal server error: database connection refused', 500)
    );

    render(<RegisterPage />);
    fillValidForm();
    fireEvent.submit(screen.getByRole('button').closest('form') as HTMLElement);

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('errorRequestFailed');
    expect(alert).not.toHaveTextContent('database connection refused');
  });
});

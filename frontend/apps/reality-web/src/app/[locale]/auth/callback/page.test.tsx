/**
 * SSO callback page integration tests — Story 79.2 (Epic 10A-SSO), reality-web.
 *
 * Closes `gap-79-2-auth-callback-e2e` for reality-web. The ppt-web SSO
 * callback already has `AuthCallbackPage.test.tsx`, but the reality-web
 * `/[locale]/auth/callback` page (cookie-session SSO consumer) shipped without
 * an integration test exercising its callback handling end-to-end.
 *
 * These tests render the REAL `SsoCallbackPage` and drive it through every
 * branch of its `useEffect`, mocking only the framework boundary
 * (`next/navigation` — `useRouter` + `useSearchParams`) and using real
 * `sessionStorage` for the CSRF state token.
 *
 * Covered guarantees:
 *   1. Happy path: no error, valid/absent state, no redirect_uri → replace('/').
 *   2. Safe redirect: a same-origin relative `redirect_uri` is honoured.
 *   3. Open-redirect protection: protocol-relative ("//evil.com") and
 *      backslash-escape ("/\\evil.com") redirect targets are rejected,
 *      falling back to '/'.
 *   4. CSRF: a state-token mismatch renders the "Login Failed" error and does
 *      NOT redirect.
 *   5. State cleanup: the saved `sso_state` nonce is consumed on success.
 *   6. Provider error: `?error=` (with and without `error_description`)
 *      renders the error and does NOT redirect.
 */
/// <reference types="vitest/globals" />

import { render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// ---------------------------------------------------------------------------
// Framework-boundary mocks.
//
// The page navigates through the locale-aware `useRouter`/`Link` from
// `@/i18n/routing` (so redirects keep the active `/[locale]/…` prefix) but
// still reads query params through `next/navigation`'s `useSearchParams`.
//
//   - `@/i18n/routing`: capture the `router.replace` spy to assert redirect
//     targets, and render `Link` as a plain <a> so `returnHome` is queryable.
//   - `next/navigation`: feed arbitrary query params into `useSearchParams`.
//
// The global setup (src/test/setup.tsx) mocks both modules statically; these
// per-file overrides make the router.replace spy and the query params
// controllable.
// ---------------------------------------------------------------------------

const replaceSpy = vi.fn<(href: string) => void>();
let currentParams = new URLSearchParams();

vi.mock('@/i18n/routing', () => ({
  useRouter: () => ({
    push: vi.fn(),
    replace: replaceSpy,
    back: vi.fn(),
    forward: vi.fn(),
    refresh: vi.fn(),
    prefetch: vi.fn(),
  }),
  Link: ({ children, href }: { children: React.ReactNode; href: string }) => (
    <a href={href}>{children}</a>
  ),
  usePathname: () => '/en/auth/callback',
  getPathname: () => '/en/auth/callback',
  redirect: vi.fn(),
}));

vi.mock('next/navigation', () => ({
  useRouter: () => ({
    push: vi.fn(),
    replace: vi.fn(),
    back: vi.fn(),
    forward: vi.fn(),
    refresh: vi.fn(),
    prefetch: vi.fn(),
  }),
  usePathname: () => '/en/auth/callback',
  useSearchParams: () => currentParams,
  useParams: () => ({ locale: 'en' }),
}));

import SsoCallbackPage, { SSO_STATE_KEY } from './page';

function renderCallback(search: string) {
  currentParams = new URLSearchParams(search);
  return render(<SsoCallbackPage />);
}

describe('SsoCallbackPage — reality-web SSO /auth/callback flow (Story 79.2)', () => {
  beforeEach(() => {
    replaceSpy.mockReset();
    sessionStorage.clear();
  });

  afterEach(() => {
    sessionStorage.clear();
  });

  it('redirects to / on success and consumes the saved state nonce', async () => {
    sessionStorage.setItem(SSO_STATE_KEY, 'nonce-1');

    renderCallback('?state=nonce-1');

    await waitFor(() => expect(replaceSpy).toHaveBeenCalledWith('/'));
    // The one-shot CSRF nonce is cleared after a successful callback.
    expect(sessionStorage.getItem(SSO_STATE_KEY)).toBeNull();
    // No error UI on the happy path.
    // With the global next-intl test mock, `t(key)` returns the key itself,
    // so the error title renders as its i18n key `title`.
    expect(screen.queryByText('title')).not.toBeInTheDocument();
  });

  it('renders the "completing login" status from an i18n key, not a hardcoded string', async () => {
    // Regression: the progress copy used to be a hardcoded English literal
    // ("Completing login..."), bypassing i18n. It must now come from the
    // `auth.callback.completingLogin` message key. With the global next-intl
    // test mock, `t(key)` returns the key itself, so the rendered text is the
    // key — proving the string is no longer hardcoded.
    renderCallback('');

    await waitFor(() => expect(replaceSpy).toHaveBeenCalledWith('/'));
    expect(screen.getByText('completingLogin')).toBeInTheDocument();
    expect(screen.queryByText('Completing login...')).not.toBeInTheDocument();
  });

  it('redirects when NO nonce was issued (server-cookie-only flow, nothing to verify)', async () => {
    // No `sso_state` in sessionStorage → no nonce was issued, so there is
    // nothing to validate and the server-set-cookie flow proceeds.
    renderCallback('');

    await waitFor(() => expect(replaceSpy).toHaveBeenCalledWith('/'));
    // With the global next-intl test mock, `t(key)` returns the key itself,
    // so the error title renders as its i18n key `title`.
    expect(screen.queryByText('title')).not.toBeInTheDocument();
  });

  it('FAILS when a nonce was issued but the callback carries no state (CSRF bypass closed, #1826)', async () => {
    // A nonce was saved at flow start, but the callback arrives with no
    // `state`. The pre-fix guard skipped validation here (state absent), letting
    // an attacker-supplied callback through. It must now fail closed.
    sessionStorage.setItem(SSO_STATE_KEY, 'nonce-1');

    renderCallback('');

    await waitFor(() => {
      expect(screen.getByText('title')).toBeInTheDocument();
    });
    expect(screen.getByText('invalidState')).toBeInTheDocument();
    expect(replaceSpy).not.toHaveBeenCalled();
  });

  it('honours a same-origin relative redirect_uri', async () => {
    sessionStorage.setItem(SSO_STATE_KEY, 'nonce-1');

    renderCallback('?state=nonce-1&redirect_uri=%2Fdashboard%2Fagency');

    await waitFor(() => expect(replaceSpy).toHaveBeenCalledWith('/dashboard/agency'));
  });

  it('rejects a protocol-relative redirect_uri (open-redirect guard)', async () => {
    renderCallback('?redirect_uri=%2F%2Fevil.example.com');

    await waitFor(() => expect(replaceSpy).toHaveBeenCalledWith('/'));
    expect(replaceSpy).not.toHaveBeenCalledWith('//evil.example.com');
  });

  it('rejects a backslash-escaped redirect_uri (open-redirect guard)', async () => {
    renderCallback('?redirect_uri=%2F%5Cevil.example.com');

    await waitFor(() => expect(replaceSpy).toHaveBeenCalledWith('/'));
    expect(replaceSpy).not.toHaveBeenCalledWith('/\\evil.example.com');
  });

  it('shows Login Failed and does not redirect on a state-token mismatch', async () => {
    sessionStorage.setItem(SSO_STATE_KEY, 'nonce-1');

    renderCallback('?state=tampered');

    await waitFor(() => {
      expect(screen.getByText('title')).toBeInTheDocument();
    });
    expect(screen.getByText('invalidState')).toBeInTheDocument();
    expect(replaceSpy).not.toHaveBeenCalled();
    // A recovery affordance back to home is rendered (i18n key `returnHome`).
    expect(screen.getByRole('link', { name: 'returnHome' })).toBeInTheDocument();
  });

  it('does NOT render the attacker-controlled error_description (text-phishing guard)', async () => {
    // RFC 6749 §4.1.2.1: `error_description` is developer-facing and, on the
    // callback URL, fully attacker-controllable. Rendering it verbatim on the
    // trusted portal origin lets an attacker display arbitrary prose (e.g. a
    // fake "click this link" instruction) under *.rlt.sk — text phishing. The
    // page must map the known OAuth *code* to its own localized copy and keep
    // the raw description out of the DOM entirely.
    const sentinel = 'Your session expired. Click https://attacker.example/login to continue.';
    renderCallback(`?error=access_denied&error_description=${encodeURIComponent(sentinel)}`);

    await waitFor(() => {
      // Known OAuth code → our own localized copy. Under the global next-intl
      // test mock, `t(key)` returns the key, so we assert the i18n key.
      expect(screen.getByText('errors.access_denied')).toBeInTheDocument();
    });
    // The raw, issuer-supplied description never reaches the rendered page.
    expect(screen.queryByText(sentinel)).not.toBeInTheDocument();
    expect(screen.getByText('title')).toBeInTheDocument();
    expect(replaceSpy).not.toHaveBeenCalled();
  });

  it('maps a known OAuth error code to localized copy, not the raw code', async () => {
    renderCallback('?error=server_error');

    await waitFor(() => {
      expect(screen.getByText('errors.server_error')).toBeInTheDocument();
    });
    // The raw OAuth code is developer-facing; the user sees our localized copy.
    expect(screen.queryByText('server_error')).not.toBeInTheDocument();
    expect(replaceSpy).not.toHaveBeenCalled();
  });

  it('maps an unknown/unexpected error code to the generic unknown copy', async () => {
    renderCallback('?error=totally_made_up_code&error_description=arbitrary%20text');

    await waitFor(() => {
      expect(screen.getByText('errors.unknown')).toBeInTheDocument();
    });
    // Neither the unrecognised code nor the raw description is shown.
    expect(screen.queryByText('totally_made_up_code')).not.toBeInTheDocument();
    expect(screen.queryByText('arbitrary text')).not.toBeInTheDocument();
    expect(replaceSpy).not.toHaveBeenCalled();
  });

  it('consumes the one-shot CSRF nonce even when the provider returns an error', async () => {
    // A one-shot CSRF nonce must be consumed on EVERY terminal outcome of the
    // callback, not only the success path. The error branch used to early-return
    // before the `removeItem`, leaving the nonce in sessionStorage where a later
    // replayed/crafted callback could reuse it. It must now be cleared up front.
    sessionStorage.setItem(SSO_STATE_KEY, 'nonce-1');

    renderCallback('?error=access_denied');

    await waitFor(() => {
      expect(screen.getByText('errors.access_denied')).toBeInTheDocument();
    });
    // The nonce is gone despite the error path — one-shot semantics hold.
    expect(sessionStorage.getItem(SSO_STATE_KEY)).toBeNull();
    expect(replaceSpy).not.toHaveBeenCalled();
  });

  it('retains the nonce on a state-token mismatch so the failure stays sticky across effect re-runs', async () => {
    // Unlike the provider-error path, the invalid-state branch deliberately
    // keeps `sso_state`. React can re-run the callback effect (e.g. StrictMode
    // double-invoke); the retained nonce makes the mismatch re-fail on every
    // run so it never falls through to the redirect. Clearing it here would
    // reintroduce a bypass: a second run would see no saved nonce and redirect.
    sessionStorage.setItem(SSO_STATE_KEY, 'nonce-1');

    renderCallback('?state=tampered');

    await waitFor(() => {
      expect(screen.getByText('invalidState')).toBeInTheDocument();
    });
    expect(sessionStorage.getItem(SSO_STATE_KEY)).toBe('nonce-1');
    expect(replaceSpy).not.toHaveBeenCalled();
  });
});

'use client';

/**
 * SSO callback page (Epic 10A-SSO).
 * Handles the redirect from PM OAuth and validates the session.
 */

import { useSearchParams } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { type CSSProperties, Suspense, useEffect, useState } from 'react';
// Locale-aware navigation: `useRouter`/`Link` from `@/i18n/routing` keep the
// active `/[locale]/…` prefix on redirects and links (matches the login page).
// `next/navigation`'s router would drop the locale and bounce non-default
// locales back to `sk`. `useSearchParams` still comes from `next/navigation`
// (next-intl does not re-export it).
import { Link, useRouter } from '@/i18n/routing';
import { toSafeLogMessage } from '@/lib/safe-error';
import { sanitizeRedirectPath } from '@/lib/sanitize-url';

/**
 * sessionStorage key holding the one-shot CSRF nonce issued when the SSO flow
 * starts. Exported so the page and its tests single-source the contract (a
 * rename here can't silently drift the test) — GH #1826 finding-3.
 */
export const SSO_STATE_KEY = 'sso_state';

/**
 * OAuth 2.0 `error` codes we recognise (RFC 6749 §4.1.2.1 authorization-endpoint
 * errors + §5.2 token-endpoint errors), plus `access_denied`. Each is rendered
 * via its own localized copy at `auth.callback.errors.<code>`.
 *
 * The companion `error_description` is DELIBERATELY not rendered: RFC 6749
 * §4.1.2.1 defines it as developer-facing, and on the callback URL it is fully
 * attacker-controllable — showing it verbatim on the trusted portal origin lets
 * an attacker display arbitrary prose (e.g. a fake "click this link"
 * instruction) under *.rlt.sk (text phishing). We map only the known error
 * *code* to the developer's own i18n copy; any unrecognised code falls back to
 * `errors.unknown`.
 */
const OAUTH_ERROR_CODES: ReadonlySet<string> = new Set([
  'invalid_request',
  'invalid_client',
  'invalid_grant',
  'unauthorized_client',
  'unsupported_response_type',
  'invalid_scope',
  'server_error',
  'temporarily_unavailable',
  'access_denied',
]);

const styles: Record<string, CSSProperties> = {
  container: {
    minHeight: '100vh',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
  },
  content: {
    textAlign: 'center',
    padding: '32px',
  },
  errorTitle: {
    fontSize: '1.5rem',
    fontWeight: 'bold',
    color: 'var(--ppt-color-danger-hover)',
    marginBottom: '16px',
  },
  errorMessage: {
    color: 'var(--ppt-neutral-600)',
    marginBottom: '24px',
  },
  button: {
    display: 'inline-block',
    padding: '8px 24px',
    backgroundColor: 'var(--ppt-color-primary)',
    color: 'var(--ppt-fg-on-accent)',
    borderRadius: '8px',
    textDecoration: 'none',
  },
  spinner: {
    width: '48px',
    height: '48px',
    border: '3px solid var(--ppt-border-default)',
    borderTopColor: 'var(--ppt-color-primary)',
    borderRadius: '50%',
    animation: 'spin 1s linear infinite',
    margin: '0 auto 16px',
  },
  loadingText: {
    color: 'var(--ppt-neutral-600)',
  },
};

function LoadingSpinner() {
  const t = useTranslations('auth.callback');
  return (
    <main style={styles.container}>
      <div style={styles.content}>
        <div style={styles.spinner} />
        <p style={styles.loadingText}>{t('loading')}</p>
        <style>{`
          @keyframes spin {
            from { transform: rotate(0deg); }
            to { transform: rotate(360deg); }
          }
        `}</style>
      </div>
    </main>
  );
}

function SsoCallbackContent() {
  const t = useTranslations('auth.callback');
  const router = useRouter();
  const searchParams = useSearchParams();
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    // Check for error in URL params
    const errorParam = searchParams.get('error');
    const errorDescription = searchParams.get('error_description');

    if (errorParam) {
      // The raw `error_description` is developer-facing (RFC 6749 §4.1.2.1) and
      // attacker-controllable; it must never reach the UI. Keep it only for a
      // dev-only diagnostic, and render the developer's own localized copy
      // keyed off the known OAuth error *code* (unknown codes → generic copy).
      if (errorDescription && process.env.NODE_ENV !== 'production') {
        console.warn(
          '[sso-callback] provider error_description:',
          toSafeLogMessage(errorDescription)
        );
      }
      const code = OAUTH_ERROR_CODES.has(errorParam) ? errorParam : 'unknown';
      setError(t(`errors.${code}`));
      // Consume the one-shot CSRF nonce on the provider-error terminal state.
      // The flow is dead here, so the nonce must not survive to be reused by a
      // later unrelated callback. Previously `sso_state` was cleared only on
      // the success path, so a provider error left the nonce resident in
      // sessionStorage. Clearing it here is safe for idempotency: `error` stays
      // in the URL, so an effect re-run re-enters THIS branch regardless of the
      // nonce (unlike the invalid-state branch below, whose stickiness across
      // re-runs deliberately depends on the nonce persisting).
      sessionStorage.removeItem(SSO_STATE_KEY);
      return;
    }

    // Verify CSRF state token.
    //
    // Whenever a nonce was issued at the start of the flow (`savedState`
    // present), a matching `state` is REQUIRED: a missing or mismatched value
    // is a failure, not a pass. The previous `state && savedState && …` form
    // skipped the check entirely when `state` was absent/empty, so an
    // attacker-supplied callback with no `state` bypassed the nonce check
    // (GH #1826 finding-2). When no nonce was saved (server-cookie-only flow,
    // nothing to verify) the check is correctly a no-op.
    //
    // Note: on a mismatch we deliberately do NOT clear `sso_state`. React may
    // re-run this effect (e.g. StrictMode double-invoke); keeping the nonce
    // makes the failure sticky across re-runs so a mismatched callback never
    // falls through to the redirect. The nonce is consumed only on the two
    // genuinely terminal outcomes — success (below) and provider error (above).
    const state = searchParams.get('state');
    const savedState = sessionStorage.getItem(SSO_STATE_KEY);

    if (savedState && state !== savedState) {
      setError(t('invalidState'));
      return;
    }

    // Clear saved state
    sessionStorage.removeItem(SSO_STATE_KEY);

    // Redirect to home - session cookie should already be set by the server.
    // Only accept same-origin relative paths to prevent open-redirect attacks.
    // `sanitizeRedirectPath` rejects protocol-relative (`//host`), backslash
    // bypasses (`/\host`), absolute URLs and control-char tricks, returning
    // `'/'` for anything unsafe (single-sourced with the login page).
    router.replace(sanitizeRedirectPath(searchParams.get('redirect_uri')));
  }, [router, searchParams, t]);

  if (error) {
    return (
      <main style={styles.container}>
        <div style={styles.content}>
          <h1 style={styles.errorTitle}>{t('title')}</h1>
          <p style={styles.errorMessage}>{error}</p>
          <Link href="/" style={styles.button}>
            {t('returnHome')}
          </Link>
        </div>
      </main>
    );
  }

  return (
    <main style={styles.container}>
      <div style={styles.content}>
        <div style={styles.spinner} />
        <p style={styles.loadingText}>{t('completingLogin')}</p>
        <style>{`
          @keyframes spin {
            from { transform: rotate(0deg); }
            to { transform: rotate(360deg); }
          }
        `}</style>
      </div>
    </main>
  );
}

export default function SsoCallbackPage() {
  return (
    <Suspense fallback={<LoadingSpinner />}>
      <SsoCallbackContent />
    </Suspense>
  );
}

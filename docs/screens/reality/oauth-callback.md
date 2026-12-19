---
id: reality/oauth-callback
name: OAuth Callback
product: reality
sitemapRefs:
  reality-web: reality-auth-callback
implementations:
  reality-web:
    route: "/auth/callback"
    component: SsoCallbackPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: partial
  mobile-native:
    buildStatus: n/a
    redesignStatus: n/a
    apiStatus: n/a
relatedScreens:
  - id: reality/home
    rel: parent
  - id: reality/auth-login
    rel: sibling
useCases: []
endpoints: []
epics: []
diagrams: []
owner: reality-frontend
---

## Functionality Checklist

<!-- tag with [w] / [m] / [w,m] / [-] -->
- [x] [w] Render a loading spinner while the SSO redirect from the PM OAuth provider is being processed (session cookie is set server-side)
- [x] [w] On success, redirect to the sanitised `redirect_uri` (same-origin relative path only, via `sanitizeRedirectPath`) using the locale-aware router
- [x] [w] Verify the one-shot CSRF `state` nonce against the `sso_state` sessionStorage value; a missing/mismatched `state` when a nonce was issued is a failure (GH #1826)
- [x] [w] Map a known OAuth `error` code to localized `auth.callback.errors.<code>` copy (unknown → `errors.unknown`); never render the attacker-controllable `error_description`
- [x] [w] Consume the one-shot `sso_state` nonce on every terminal outcome — success and provider-error — so a failed attempt can't leave a reusable nonce (PR #4184)

## States

- **Empty**: n/a — the page always resolves to one of loading / redirect / error.
- **Loading**: spinner with `auth.callback.completingLogin` (and `loading` in the Suspense fallback) while the effect runs and the redirect is pending.
- **Error**: error card with `auth.callback.title`, a localized message, and a "return home" link. Shown for a provider `error` param (mapped code copy) or an invalid/mismatched CSRF `state` (`invalidState`).

## Notes

### Broader context

SSO callback handler for the Reality Portal (Epic 10A-SSO). Receives the redirect from the PM OAuth provider at `/[locale]/auth/callback`, validates the one-shot CSRF nonce, surfaces provider errors as localized copy, and redirects home on success. Sibling of the Reality login page, with which it shares the `sanitizeRedirectPath` open-redirect guard.

### Specific (recent)

- **One-shot CSRF nonce consumed on the provider-error path (PR #4184, merged):** the handler previously cleared the one-shot `sso_state` nonce only on the success path; a provider `?error=...` early-returned before the `removeItem`, leaving the nonce resident in sessionStorage where a later unrelated callback could reuse it. The error branch now calls `sessionStorage.removeItem(SSO_STATE_KEY)` before returning, so the nonce is consumed on both genuinely terminal outcomes (success + provider error). Idempotent: `error` stays in the URL so an effect re-run re-enters the same branch regardless of the nonce. **Deliberate exception:** the invalid-`state` (mismatch) branch intentionally *retains* the nonce — its stickiness across React effect re-runs (e.g. StrictMode double-invoke) depends on the nonce persisting; clearing it there would let a second run see no saved nonce and fall through to the redirect, reopening the bypass. Pinned by two characterization tests in `page.test.tsx`.
- **Error copy hardening (PR #4087 / #1826 / #1987):** the attacker-controllable OAuth `error_description` is never rendered (dev-only log via `toSafeLogMessage`); only the known OAuth error *code* is mapped to localized `auth.callback.errors.<code>` copy (unknown → `errors.unknown`). The CSRF state check requires a matching `state` whenever a nonce was issued, closing the no-`state` bypass (GH #1826 finding-2).
- Redirect target is sanitised through the shared `sanitizeRedirectPath()` (`src/lib/sanitize-url.ts`), single-sourced with the Reality login page; locale-aware `useRouter`/`Link` from `@/i18n/routing` keep the `/[locale]/…` prefix on redirects and links.

## Agent Log

<!-- newest entries on top -->

- 2026-12-19 — agent: screen-map drift reconcile for PR #4184 ("consume one-shot SSO CSRF nonce on provider-error path"; merged). Fixed frontmatter `component` `OAuthCallbackPage` → `SsoCallbackPage` (actual default export in `frontend/apps/reality-web/src/app/[locale]/auth/callback/page.tsx`) and added `route: "/auth/callback"`. Fleshed out the Functionality Checklist and States from the shipped handler and documented the nonce-lifecycle error-handling change (plus the deliberate invalid-state retention) under Notes > Specific; added `reality/auth-login` as a sibling related screen. `buildStatus: shipped` / `apiStatus: partial` unchanged — security/error-handling hardening of a shipped screen, no route or endpoint-surface change. Docs-only; `/screens validate` clean.
- 2026-05-08 — init: created from scan (source: sitemap)

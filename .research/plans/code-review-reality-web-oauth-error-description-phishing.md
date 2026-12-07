# code-review-reality-web-oauth-error-description-phishing

**Vector:** security
**Score:** 2
**Source:** rotating-expert-review 2026-12-06 reality-web (frontend)
**Confidence:** high

## Hypothesis
The Reality SSO callback at `frontend/apps/reality-web/src/app/[locale]/auth/callback/page.tsx:99`
sets its visible error message to the raw `error_description` URL parameter
(`setError(errorDescription || errorParam)`), which is then rendered verbatim
at line 136 (`<p style={styles.errorMessage}>{error}</p>`). React escapes HTML,
so this is not XSS — but any attacker who can direct a victim to the trusted
reality-web origin with `?error=…&error_description=<arbitrary text>` can display
an arbitrary message on the real portal domain (text phishing). RFC 6749
§4.1.2.1 defines `error_description` as developer-facing only and warns against
rendering it to end users; map the known OAuth `error` codes to localized
strings via the existing `useTranslations('auth.callback')` namespace instead.

## Evidence
- `frontend/apps/reality-web/src/app/[locale]/auth/callback/page.tsx:95-101` — `errorDescription` is read from the URL and passed straight into `setError`.
- `frontend/apps/reality-web/src/app/[locale]/auth/callback/page.tsx:131-143` — `error` is rendered as the visible page body under the trusted origin, with no sanitisation layer.
- RFC 6749 §4.1.2.1 — `error_description` is developer-facing, not UI copy.
- Phase 1.5 reality-web segment review 2026-12-06 — signal `code-review-reality-web-oauth-error-description-phishing`, confidence high.

## Files
- `frontend/apps/reality-web/src/app/[locale]/auth/callback/page.tsx:99`
- `frontend/apps/reality-web/messages/en.json`
- `frontend/apps/reality-web/messages/sk.json`
- `frontend/apps/reality-web/messages/cs.json`
- `frontend/apps/reality-web/messages/de.json`

## Dependencies

## Required capabilities
- [ ] C1 — Systematic debugging
- [ ] C2 — Seed data
- [ ] C3 — Dev instance running
- [ ] C4 — Browser
- [ ] C5 — ADB device
- [x] C6 — Verification before completion
- [ ] C7 — Code-review reception

Mode: cloud-ok

## Repro steps
1. Serve the reality-web dev build (`pnpm --filter @ppt/reality-web dev`).
2. Open `http://localhost:3000/sk/auth/callback?error=unauthorized&error_description=Your%20session%20expired.%20Click%20https%3A%2F%2Fattacker.example%2Flogin%20to%20continue.`
3. Expected: a localized "SSO failed — try again" message with no attacker-controlled text.
   Actual: the raw `error_description` is rendered verbatim under the trusted domain.

## Suggested approach
1. Add an `OAUTH_ERROR_CODES` allow-list (`invalid_request`, `invalid_client`, `invalid_grant`, `unauthorized_client`, `unsupported_response_type`, `invalid_scope`, `server_error`, `temporarily_unavailable`, plus `access_denied`) mapped to i18n keys under `auth.callback.errors.<code>` in all 4 message files.
2. In `page.tsx:94-101`, replace `setError(errorDescription || errorParam)` with a helper that validates `errorParam` against the allow-list and returns `t('errors.' + code)` on hit or `t('errors.unknown')` otherwise; `errorDescription` is consumed only for a `toSafeLogMessage(errorDescription)` dev-log call and never reaches `setError`.
3. Keep `errorDescription` out of the UI bundle entirely; the helper returns a translated string, so `error` state is always developer-controlled copy.
4. Add messages `errors.access_denied`, `errors.unknown`, `errors.server_error` (etc.) to all 4 locale files; keep keys stable (grep-friendly) for the test.
5. Audit siblings: `frontend/apps/reality-web/src/app/[locale]/auth/{login,register,forgot-password,reset-password}/page.tsx` already render raw `AuthApiError.message` (tracked separately as `code-review-reality-web-auth-error-message-bypass`) — leave for that plan, note the overlap.

## Alternatives considered
- **Sanitize `error_description` client-side (strip URLs / HTML, cap length)** — rejected because the phishing payload need not contain a URL or markup; even plain prose on the trusted domain is the attack. Drop the parameter entirely instead.
- **Render `error_description` only when the `error` code is in an allow-list** — rejected because the whole value of the allow-list is to use the *developer's* copy (via i18n) instead of the issuer's. Trusting the issuer's `error_description` even on known codes still lets the IdP (or an attacker spoofing an IdP response) push arbitrary text to the user.

## Root-cause trace
1. Symptom: an attacker-chosen string appears under the real reality-web domain whenever the user is directed to `/auth/callback?error=…&error_description=…`.
2. ← `page.tsx:99` passes the raw URL parameter into `setError`.
3. ← `page.tsx:136` renders the `error` state as the page body without re-mapping.
4. Origin: the callback handler landed in Epic 10A-SSO; the read-from-URL path has existed since the page was first written and was never updated when the `useAuthErrorMessage` helper was added for `/account/profile` and `/account/password`.

## Test plan
- [ ] `frontend/apps/reality-web/src/app/[locale]/auth/callback/page.test.tsx` — new integration test that mounts `SsoCallbackContent` with `search={error: 'unauthorized', error_description: '<unique sentinel>'}` and asserts the sentinel is NOT present in the rendered DOM; asserts the localized `errors.access_denied` copy IS present.
- [ ] Snapshot/i18n test asserting all 4 locale files have matching `auth.callback.errors.*` keys.
- [ ] Command: `cd frontend && pnpm --filter @ppt/reality-web test -- auth/callback` must go from red (today) to green after the fix.

## Out of scope
- Rewriting the sibling auth pages (login/register/forgot-password/reset-password) — tracked separately as `code-review-reality-web-auth-error-message-bypass`.
- Server-side logging of the raw `error_description` for ops triage — fine to keep, but out of scope for this plan.
- OAuth protocol compliance review beyond this surface.

## After-merge
- Move this file to `plans/_archive/code-review-reality-web-oauth-error-description-phishing.md`
- Mark the matching `backlog.json` row as `status: "done"`

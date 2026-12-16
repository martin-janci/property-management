/**
 * `fetch` with the admin MFA step-up flow.
 *
 * Every capability-gated api-server endpoint answers
 * `401 { "error": "mfa_required" }` once the operator's 15-minute MFA window
 * has lapsed (`admin_core::RequireCapability`, step 4). The `@ppt/api-client`
 * hooks already prompt for a code and retry; pages that call `fetch` directly
 * did not, so they showed an empty table or a bare "401" until the operator
 * happened to visit a page that used the hooks.
 *
 * `fetchWithMfa` keeps the exact `fetch(input, init)` call shape (so existing
 * call sites and their tests are unchanged), detects the `mfa_required`
 * marker, opens the shared `<MfaChallengeModal>` through the handler that
 * `<MfaWrapper>` registers, and retries the request once on success.
 */

import { type MfaChallengeHandler, setMfaChallengeHandler } from '@ppt/api-client';

let challengeHandler: MfaChallengeHandler | null = null;

/**
 * Registration seam for `<MfaChallengeProvider registerHandler>`. Feeds both
 * the api-client interceptor and `fetchWithMfa`. Module-level so its identity
 * is stable across renders.
 */
export function registerMfaChallengeHandler(fn: MfaChallengeHandler | null): void {
  challengeHandler = fn;
  setMfaChallengeHandler(fn);
}

async function isMfaRequired(res: Response): Promise<boolean> {
  if (res.status !== 401 || typeof res.clone !== 'function') return false;
  try {
    const body = (await res.clone().json()) as { error?: unknown } | null;
    return body?.error === 'mfa_required';
  } catch {
    return false;
  }
}

export async function fetchWithMfa(input: string, init?: RequestInit): Promise<Response> {
  const res = await fetch(input, init);
  if (!challengeHandler || !(await isMfaRequired(res))) return res;
  let verified = false;
  try {
    verified = await challengeHandler();
  } catch {
    verified = false;
  }
  // Cancelled or failed challenge: surface the original 401 to the caller.
  if (!verified) return res;
  return fetch(input, init);
}

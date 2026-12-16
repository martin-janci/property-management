/** Returns true when localStorage is accessible (guards against private-mode and SSR). */
export function isLocalStorageAvailable(): boolean {
  try {
    if (typeof window === 'undefined') return false;
    const key = '__storage_test__';
    window.localStorage.setItem(key, key);
    window.localStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}

// ============================================================================
// Auth-scoped localStorage (purged on logout)
// ============================================================================

/**
 * localStorage key PREFIX for the in-progress dispute-filing draft (Epic 80,
 * AC-4). The concrete key is namespaced per user —
 * {@link disputeFilingDraftKey} returns `${DISPUTE_FILING_DRAFT_KEY}:${userId}`.
 *
 * SECURITY: the draft holds a legally-meaningful, often sensitive free-text
 * dispute description. It must never be restored into a DIFFERENT user's form.
 * `AuthContext.logout` purges it, but a session can end WITHOUT an explicit
 * logout (a silent-refresh failure in `refreshTokenInternal`, or the cold-boot
 * stale-token purge) — neither of those paths runs
 * {@link purgeAuthedLocalStorage}. Namespacing the key per user id closes the
 * cross-user leak independently of the purge: on a shared workstation, the next
 * user's key never collides with the previous user's, so the restore cannot
 * cross a user boundary. See the dispute-draft cross-user leak finding.
 */
export const DISPUTE_FILING_DRAFT_KEY = 'ppt-dispute-filing-draft';

/**
 * Build the per-user localStorage key for the dispute-filing draft.
 *
 * `userId` should be the authenticated user's stable id. A missing / empty id
 * falls back to the bare prefix so the hook still functions in degenerate
 * cases, but callers on the authenticated filing path always pass a real id so
 * drafts are isolated per user.
 */
export function disputeFilingDraftKey(userId: string | null | undefined): string {
  return userId ? `${DISPUTE_FILING_DRAFT_KEY}:${userId}` : DISPUTE_FILING_DRAFT_KEY;
}

/**
 * localStorage key PREFIX for the command-palette "recent commands" list
 * (Epic 129). The concrete key is namespaced per user —
 * {@link commandPaletteRecentKey} returns `${COMMAND_PALETTE_RECENT_KEY}:${userId}`.
 *
 * SECURITY: the recent-command list reveals what a user has been doing (which
 * buildings/faults/settings they navigated to). Stored under a single global
 * key it survived logout and surfaced for the NEXT user on a shared browser —
 * a cross-user information leak. Namespacing the key per user id isolates each
 * user's list, and listing the prefix in {@link AUTHED_LOCAL_STORAGE_KEY_PREFIXES}
 * makes `AuthContext.logout` purge it (the bare legacy key included).
 */
export const COMMAND_PALETTE_RECENT_KEY = 'ppt-command-palette-recent';

/**
 * Build the per-user localStorage key for the command-palette recent list.
 *
 * A missing / empty `userId` falls back to the bare prefix so the palette still
 * works when rendered outside an authenticated session (e.g. in isolation),
 * but the authenticated app always supplies a real id so recents are isolated
 * per user.
 */
export function commandPaletteRecentKey(userId: string | null | undefined): string {
  return userId ? `${COMMAND_PALETTE_RECENT_KEY}:${userId}` : COMMAND_PALETTE_RECENT_KEY;
}

/**
 * localStorage key PREFIXES that hold user-/tenant-scoped data persisted
 * OUTSIDE the TanStack Query cache (which `AuthContext.logout` purges
 * separately via {@link AUTHED_QUERY_KEY_ROOTS}). These are feature-local
 * persisted stores — e.g. the dispute-filing draft — that would otherwise
 * survive logout and leak into the next session on a shared workstation.
 * `AuthContext.logout` calls {@link purgeAuthedLocalStorage} to drop every key
 * matching one of these prefixes (the bare prefix itself and all per-user
 * `${prefix}:${userId}` variants).
 *
 * The auth token keys (`ppt_access_token`, `ppt_user`, `ppt_tenants`, …) are
 * NOT listed here — they are owned and cleared by `tokenStorage.clear()`.
 *
 * When you add a new auth-scoped localStorage key, add its prefix here too.
 */
export const AUTHED_LOCAL_STORAGE_KEY_PREFIXES = [
  DISPUTE_FILING_DRAFT_KEY,
  COMMAND_PALETTE_RECENT_KEY,
] as const;

/** True when `key` is the bare prefix or a `${prefix}:…` namespaced variant. */
function matchesAuthedPrefix(key: string): boolean {
  return AUTHED_LOCAL_STORAGE_KEY_PREFIXES.some(
    (prefix) => key === prefix || key.startsWith(`${prefix}:`)
  );
}

/**
 * Remove every localStorage entry whose key matches an
 * {@link AUTHED_LOCAL_STORAGE_KEY_PREFIXES} prefix — covering both the bare key
 * and all per-user namespaced variants. Best-effort and bounded: only matching
 * keys are touched, and storage errors (private mode, SSR) are swallowed so
 * logout never throws.
 */
export function purgeAuthedLocalStorage(): void {
  if (!isLocalStorageAvailable()) return;
  try {
    // Snapshot matching keys first; removing while iterating by index shifts
    // the remaining indices.
    const toRemove: string[] = [];
    for (let i = 0; i < window.localStorage.length; i++) {
      const key = window.localStorage.key(i);
      if (key != null && matchesAuthedPrefix(key)) toRemove.push(key);
    }
    for (const key of toRemove) {
      window.localStorage.removeItem(key);
    }
  } catch {
    // Storage unavailable / quota — best-effort.
  }
}

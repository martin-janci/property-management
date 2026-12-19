/**
 * Development-only diagnostic logger for ppt-web.
 *
 * Feature code frequently needs to record a caught error (or a caught-and-
 * recovered failure) for debugging. Doing that with a raw `console.error(...)`
 * in committed code logs to the *production* browser console: it adds noise for
 * end users and can leak internal error objects — or, worse, request payloads —
 * to anyone with devtools open. Routing those diagnostics through this wrapper
 * gates them on `import.meta.env.DEV`, the same convention `lib/api.ts` (retry
 * logging), `lib/websocket.ts` (`wsWarn`/`wsError`) and `lib/errorHandler.ts`
 * (raw-detail gating) already use, so Vite dead-code-eliminates the calls from
 * production bundles entirely.
 *
 * This wrapper is for developer diagnostics only. User-facing failure feedback
 * is a separate concern — keep using `useToast()` / error state for that.
 */

/** Log a diagnostic error. No-op in production builds. */
export function logError(...args: unknown[]): void {
  if (import.meta.env.DEV) {
    console.error(...args);
  }
}

/** Log a diagnostic warning. No-op in production builds. */
export function logWarn(...args: unknown[]): void {
  if (import.meta.env.DEV) {
    console.warn(...args);
  }
}

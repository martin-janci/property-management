/**
 * Core API base URL — single source of truth.
 *
 * Every generated `@ppt/api-client` factory on ppt-web (auth, buildings,
 * messaging, registry, neighbors, financial, the AuthContext user client, …)
 * must resolve its `baseUrl` from the SAME env var that `main.tsx` uses to
 * configure the shared generated `client` (`client.setConfig({ baseUrl })`) and
 * that `lib/api.ts` uses for the axios instance: `VITE_API_URL`. It is the only
 * base-URL var declared in `vite-env.d.ts`, and `vite.config.ts` documents it
 * as the one that "must be set explicitly" in production.
 *
 * Historically these per-feature factories read a *second*, undeclared var,
 * `VITE_API_BASE_URL`. The two names configured the one base URL but could
 * diverge per environment: a deployment that set only the documented
 * `VITE_API_URL` left every factory silently falling back to `''`, so core
 * requests went to the SPA origin instead of the API origin. Collapsing both
 * onto `VITE_API_URL` here removes that split and keeps every request pointed
 * at the same origin in every environment.
 *
 * Empty string (local dev / same-origin deploy) is the correct default: the
 * generated clients already carry the `/api/v1` path prefix, and Vite's
 * dev-server proxy forwards `/api/*` to the api-server (see `vite.config.ts`).
 */
export const API_BASE_URL: string = import.meta.env.VITE_API_URL ?? '';

/**
 * Shared server-side API-base / site-URL resolution for reality-web SSR paths.
 *
 * The host-inference + resolve logic below was previously copied verbatim into
 * three separate server call sites:
 *   - src/app/[locale]/listings/[slug]/page.tsx  (listing fetch)
 *   - src/lib/layout.ts                          (resolved-layout fetch)
 *   - src/app/env.js/route.ts                    (window.__ENV__ bootstrap)
 * This module is now the single source of truth for all three.
 *
 * The client-side counterpart in src/lib/env.ts (which reads window.location /
 * window.__ENV__) is intentionally kept separate: it runs in the browser, never
 * sees a Host header carrying a port or arbitrary case, and has its own
 * worktree-rewrite rules that don't apply to SSR fetches.
 */

/**
 * Reduce an inbound Host header to a bare, lowercased hostname.
 *
 * A Host header may carry a port (`rlt.sk:443`) and arbitrary case, unlike the
 * browser's `window.location.hostname`, so strip the port and lowercase before
 * matching. Returns null when there is nothing to match on.
 */
function bareHostOf(host: string | null): string | null {
  const bareHost = host?.split(':')[0]?.toLowerCase();
  return bareHost ? bareHost : null;
}

/**
 * Infer the reality-server API base URL from the inbound Host header.
 *
 * Returns null for any host outside the known *.rlt.sk topology, so a stray
 * preview/localhost host never silently resolves to a prod API.
 */
export function inferApiBaseFromHost(host: string | null): string | null {
  const bareHost = bareHostOf(host);
  if (!bareHost) return null;
  if (bareHost === 'rlt.sk' || bareHost.endsWith('.rlt.sk')) {
    if (bareHost === 'staging.rlt.sk' || bareHost.endsWith('.staging.rlt.sk')) {
      return 'https://api.staging.rlt.sk';
    }
    return 'https://api.rlt.sk';
  }
  return null;
}

/**
 * Infer the public site URL from the inbound Host header, for the same known
 * *.rlt.sk topology. Returns null otherwise. Always https — these hosts are
 * TLS-terminated at the edge.
 */
export function inferSiteUrlFromHost(host: string | null): string | null {
  const bareHost = bareHostOf(host);
  if (!bareHost) return null;
  if (bareHost === 'rlt.sk' || bareHost.endsWith('.rlt.sk')) {
    return `https://${bareHost}`;
  }
  return null;
}

/**
 * Resolve the reality-server API base URL for an SSR fetch.
 *
 * Order (first match wins):
 *   1. REALITY_API_INTERNAL_URL — Docker-network internal reality-server URL
 *                              when set. (Not `API_INTERNAL_URL`, which means
 *                              the api-server — see `resolveTenantConfigApiBase`.)
 *   2. host inference        — authoritative for known *.rlt.sk hosts, so a
 *                              baked-in/misconfigured NEXT_PUBLIC_API_URL
 *                              (e.g. `http://localhost:8081`) can't take down
 *                              SSR on staging/prod
 *   3. NEXT_PUBLIC_API_URL   — public env
 *   4. http://localhost:8081 — dev-only fallback
 */
export function resolveApiBase(host: string | null): string {
  if (process.env.REALITY_API_INTERNAL_URL) return process.env.REALITY_API_INTERNAL_URL;
  const inferred = inferApiBaseFromHost(host);
  if (inferred) return inferred;
  return process.env.NEXT_PUBLIC_API_URL || 'http://localhost:8081';
}

/**
 * Resolve the **api-server** URL for `/tenant-config` (only api-server serves
 * that route; reality-server does not). Shared by the edge middleware (kill
 * switch) and `tenant-config.ts`; this module has no imports, so it is
 * edge-safe.
 *
 * Priority:
 * 1. `TENANT_CONFIG_API_URL` — dedicated api-server URL for reality-web, e.g.
 *    `http://api-server:8080` in docker-compose.
 * 2. `API_INTERNAL_URL` — the api-server service URL as defined by the
 *    multitenancy design / infra/caddy.
 * 3. `http://localhost:8080` — local dev default.
 *
 * Deliberately NOT `NEXT_PUBLIC_API_URL`: in reality-web that points at
 * reality-server, which 404s `/tenant-config` and silently disables tenant
 * branding and the kill switch. reality-server SSR fetches use
 * `REALITY_API_INTERNAL_URL` instead (see `resolveApiBase`).
 */
export function resolveTenantConfigApiBase(): string {
  return (
    process.env.TENANT_CONFIG_API_URL ||
    process.env.API_INTERNAL_URL ||
    'http://localhost:8080'
  ).replace(/\/+$/, '');
}

/// <reference types="vitest/globals" />
/**
 * Core API base-URL single-source-of-truth guard.
 *
 * The core API base URL on ppt-web must be configured through exactly ONE
 * environment variable, `VITE_API_URL` — the only base-URL var declared in
 * `vite-env.d.ts`, the one `main.tsx` feeds to the shared generated `client`,
 * and the one `vite.config.ts` documents as "must be set explicitly" in
 * production.
 *
 * Historically the per-feature `@ppt/api-client` factories (auth, buildings,
 * messaging, registry, neighbors, the financial route, the AuthContext user
 * client) read a *second*, undeclared var, `VITE_API_BASE_URL`. The two names
 * configured the one base URL but could diverge per environment: a deployment
 * that set only the documented `VITE_API_URL` left every factory silently
 * falling back to `''`, issuing core requests against the SPA origin instead of
 * the API origin. The fix collapses all call sites onto the `API_BASE_URL`
 * helper (`lib/apiBaseUrl.ts`), which resolves from `VITE_API_URL`.
 *
 * This guard keeps the config from re-splitting:
 *   1. No production source may read `VITE_API_BASE_URL` — reintroducing the
 *      second name fails this test until it is removed.
 *   2. The `API_BASE_URL` helper must resolve from `VITE_API_URL`.
 */
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

// Vitest runs with cwd set to this package root (apps/ppt-web).
const srcDir = join(process.cwd(), 'src');

/** True for test/spec sources — they may name the forbidden var to document it. */
function isTestFile(relPath: string): boolean {
  return /\.(test|spec)\.tsx?$/.test(relPath) || relPath.endsWith('.d.ts');
}

/** Recursively collect production `.ts`/`.tsx` sources under src/ (POSIX-relative). */
function productionSources(): string[] {
  const out: string[] = [];
  function walk(absDir: string, relDir: string): void {
    for (const entry of readdirSync(absDir, { withFileTypes: true })) {
      const rel = relDir ? `${relDir}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        walk(join(absDir, entry.name), rel);
      } else if (/\.tsx?$/.test(entry.name) && !isTestFile(rel)) {
        out.push(rel);
      }
    }
  }
  walk(srcDir, '');
  return out;
}

function readSrc(relPath: string): string {
  try {
    return readFileSync(join(srcDir, relPath), 'utf8');
  } catch {
    return '';
  }
}

describe('core API base URL — single source of truth', () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.resetModules();
  });

  it('no production source reads the split `VITE_API_BASE_URL` var', () => {
    // Match the actual env *read* (`import.meta.env.VITE_API_BASE_URL`), not a
    // mere mention of the name — the helper + this test document the retired
    // var in prose and must not flag themselves.
    const offenders = productionSources().filter((rel) =>
      /import\.meta\.env\.VITE_API_BASE_URL/.test(readSrc(rel))
    );

    expect(
      offenders,
      'A production source reads `VITE_API_BASE_URL`, re-splitting the core API ' +
        'base-URL config across two env var names. Use the `API_BASE_URL` helper ' +
        '(src/lib/apiBaseUrl.ts), which resolves from the single documented ' +
        '`VITE_API_URL` var.'
    ).toEqual([]);
  });

  it('`API_BASE_URL` resolves from VITE_API_URL', async () => {
    vi.stubEnv('VITE_API_URL', 'https://api.example.test');
    vi.resetModules();
    const { API_BASE_URL } = await import('./apiBaseUrl');
    expect(API_BASE_URL).toBe('https://api.example.test');
  });

  it('`API_BASE_URL` is the empty string when VITE_API_URL is unset (dev / same-origin)', async () => {
    vi.stubEnv('VITE_API_URL', '');
    vi.resetModules();
    const { API_BASE_URL } = await import('./apiBaseUrl');
    expect(API_BASE_URL).toBe('');
  });
});

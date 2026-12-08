/// <reference types="vitest/globals" />
/**
 * Enforcement test for the logout cache-purge allowlist.
 *
 * `AUTHED_QUERY_KEY_ROOTS` (see {@link ./queryKeys}) is the list `AuthContext`
 * iterates on logout to `removeQueries({ queryKey: [root] })` — purging every
 * tenant-/user-scoped subtree so cached data never leaks into the next session
 * on a shared workstation. Historically it was a hand-maintained list with no
 * compile/test enforcement, so a newly-added query-key factory root could ship
 * uncovered and leak across sessions (Issue #712; PR #2650 missed
 * `notification-triggers`).
 *
 * This test closes that gap by *deriving* the set of roots from the query-key
 * factories themselves and asserting each is present in the allowlist. Adding a
 * new resource to any covered factory therefore fails here until its root is
 * also added to `AUTHED_QUERY_KEY_ROOTS` — the addition is caught automatically
 * instead of relying on a reviewer to remember.
 *
 * Coverage is scoped to the factories ppt-web actually owns or consumes:
 *   - The central {@link queryKeys} factory (`lib/queryKeys.ts`) — derived from
 *     `Object.entries(queryKeys)`.
 *   - The app's feature-local `*Keys` factories — auto-discovered from every
 *     `features/**\/hooks/**\/*.{ts,tsx}` module via `import.meta.glob`, so a
 *     new hook file exporting a `*Keys` factory can't be silently omitted the
 *     way a hand-maintained list would allow — including one nested in a
 *     subdirectory under `hooks/` (Issue #2948, follow-up to PR #2943;
 *     glob-depth widened per Issue #2954).
 *   - The shared `@ppt/api-client` `*Keys` factories consumed by ppt-web for
 *     auth-/tenant-scoped data. These stay an explicit list: the full
 *     api-client roster is used by other apps and is intentionally NOT derived
 *     — most of its roots are out of scope for ppt-web's logout purge.
 */

import {
  announcementKeys,
  budgetKeys,
  buildingKeys,
  communityKeys,
  complianceKeys,
  disputeKeys,
  esignatureKeys,
  inboxKeys,
  integrationKeys,
  iotKeys,
  layoutKeys,
  leaseKeys,
  membersKeys,
  messagingKeys,
  meterKeys,
  mfaKeys,
  myUnitsKeys,
  NOTIFICATION_PREFERENCES_KEY,
  notificationTriggerKeys,
  oauthGrantKeys,
  outageKeys,
  personMonthKeys,
  portfolioPerformanceKeys,
  registryKeys,
  reportKeys,
  syndicationKeys,
  templateKeys,
  violationKeys,
  votingKeys,
} from '@ppt/api-client';
import { describe, expect, it } from 'vitest';
import { AUTHED_QUERY_KEY_ROOTS, queryKeys } from './queryKeys';

/**
 * Every query-key factory exposes an `all` tuple whose first segment is the
 * root key `removeQueries` prefix-matches against on logout.
 */
type KeyFactory = { readonly all: readonly [string, ...unknown[]] };

/**
 * A value is a root key-factory iff it carries a non-empty `all` tuple whose
 * first segment is the string root. This deliberately excludes nested
 * sub-factories (e.g. `attachmentKeys`, which spreads another factory's `all`
 * and has no `all` of its own — its root is already covered by its parent).
 */
const isKeyFactory = (val: unknown): val is KeyFactory => {
  if (typeof val !== 'object' || val === null || !('all' in val)) return false;
  const all = (val as { all: unknown }).all;
  return Array.isArray(all) && all.length > 0 && typeof all[0] === 'string';
};

/**
 * Extract the root segment, guarding the tuple shape so a future non-factory
 * entry produces a clear "not a key factory" failure rather than a confusing
 * `toContain(undefined)`.
 */
const rootOf = (name: string, factory: KeyFactory): string => {
  expect(Array.isArray(factory.all), `${name}.all must be an array`).toBe(true);
  expect(factory.all.length, `${name}.all must be a non-empty tuple`).toBeGreaterThan(0);
  expect(typeof factory.all[0], `${name}.all[0] (root) must be a string`).toBe('string');
  return factory.all[0];
};

/**
 * Best-effort root for the `it.each` case title only — never throws, so a
 * malformed factory still gets a named, isolated test row (which then fails via
 * `rootOf` inside the callback) instead of crashing suite collection.
 */
const displayRoot = (val: unknown): string =>
  isKeyFactory(val) && typeof val.all[0] === 'string' ? val.all[0] : '<invalid>';

const allowlist = new Set<string>(AUTHED_QUERY_KEY_ROOTS);

/**
 * Auto-discover every feature-local `*Keys` factory. `import.meta.glob` is
 * resolved statically by Vite/Vitest, so any new
 * `features/<x>/hooks/use<X>.ts` exporting a `<x>Keys` factory is picked up
 * automatically — no hand-maintained list to forget. Colocated test files are
 * excluded so their `describe`/`it` blocks don't execute on import.
 */
const featureModules = import.meta.glob<Record<string, unknown>>(
  ['../features/**/hooks/**/*.{ts,tsx}', '!../features/**/hooks/**/*.{test,spec}.{ts,tsx}'],
  { eager: true }
);

const featureLocalFactories: Record<string, KeyFactory> = {};
for (const mod of Object.values(featureModules)) {
  for (const [name, val] of Object.entries(mod)) {
    if (/Keys$/.test(name) && isKeyFactory(val)) {
      featureLocalFactories[name] = val;
    }
  }
}

/**
 * Raw source of every ppt-web module, so the drift guard below can see which
 * `@ppt/api-client` key factories ppt-web imports *by name* in production code.
 * `import.meta.glob` is resolved statically by Vite/Vitest.
 */
const ppptWebSources = import.meta.glob<string>('../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
});

const API_CLIENT_IMPORT_RE = /import\s+(?:type\s+)?\{([^}]*)\}\s+from\s+['"]@ppt\/api-client['"]/g;

/**
 * Matches an inline query-key whose first segment is a string literal, e.g.
 * `queryKey: ['execution-logs', orgId, query]`. Many feature hooks and page-level
 * `invalidateQueries`/`removeQueries` calls key off a raw string root instead of
 * a `*Keys` factory, so they are invisible to the factory-derived coverage above.
 * Those ad-hoc roots are exactly where logout-purge drift hides: a hook keys its
 * cache under `execution-logs` while the allow-list carries a mismatched
 * `executionLogs`, so `removeQueries({ queryKey: ['executionLogs'] })` never
 * prefix-matches and the tenant-scoped cache leaks into the next session.
 */
const INLINE_QUERY_KEY_ROOT_RE = /queryKey:\s*\[\s*['"]([a-zA-Z0-9_-]+)['"]/g;

/**
 * Every raw-string query-key root used inline in a ppt-web production module.
 * Each is a first-segment root that `removeQueries` prefix-matches on logout, so
 * every one must appear in `AUTHED_QUERY_KEY_ROOTS` or its cache survives logout.
 */
const inlineQueryKeyRoots = new Set<string>();
for (const [path, source] of Object.entries(ppptWebSources)) {
  if (/\.(test|spec)\.tsx?$/.test(path)) continue; // production modules only
  for (const match of source.matchAll(INLINE_QUERY_KEY_ROOT_RE)) {
    inlineQueryKeyRoots.add(match[1]);
  }
}

/**
 * Every `*Keys` factory ppt-web imports directly from `@ppt/api-client` in a
 * production (non-test) module. A route group that pulls a key factory in this
 * way owns its cache explicitly, so that factory must be enumerated in the
 * logout-purge coverage list — otherwise its tenant-/user-scoped cache escapes
 * the purge and leaks into the next session on a shared workstation (this is
 * exactly what happened with `personMonthKeys`, consumed by the person-months
 * route group but absent from the allow-list enforcement).
 */
const directlyImportedApiClientKeyFactories = new Set<string>();
for (const [path, source] of Object.entries(ppptWebSources)) {
  if (/\.(test|spec)\.tsx?$/.test(path)) continue; // production modules only
  for (const match of source.matchAll(API_CLIENT_IMPORT_RE)) {
    for (const raw of match[1].split(',')) {
      const name = raw
        .trim()
        .replace(/^type\s+/, '')
        .split(/\s+as\s+/)[0]
        .trim();
      if (/Keys$/.test(name)) directlyImportedApiClientKeyFactories.add(name);
    }
  }
}

describe('AUTHED_QUERY_KEY_ROOTS logout-purge coverage', () => {
  // The central factory is the primary future-addition vector: adding a new
  // resource block to `queryKeys` must not silently escape the purge.
  describe('central queryKeys factory roots', () => {
    it.each(
      Object.entries(queryKeys).map(([name, factory]) => [
        name,
        displayRoot(factory),
        factory as KeyFactory,
      ])
    )('covers queryKeys.%s (root "%s")', (name, _displayed, factory) => {
      const root = rootOf(name as string, factory as KeyFactory);
      expect(allowlist).toContain(root);
    });
  });

  // Feature-local key factories owned by ppt-web (analytics dashboards, AI chat),
  // auto-discovered from `features/**/hooks/**/*` so a new one can't be omitted.
  describe('feature-local key factories (auto-discovered)', () => {
    // Guard against a silently-empty glob (e.g. a moved directory or a typo'd
    // pattern) vacuously passing with zero coverage.
    it('discovers at least one feature-local factory', () => {
      expect(Object.keys(featureModules).length).toBeGreaterThan(0);
      expect(Object.keys(featureLocalFactories).length).toBeGreaterThan(0);
    });

    it.each(Object.entries(featureLocalFactories).map(([name, f]) => [name, displayRoot(f), f]))(
      'covers %s (root "%s")',
      (name, _displayed, f) => {
        const root = rootOf(name as string, f as KeyFactory);
        expect(allowlist).toContain(root);
      }
    );
  });

  // Shared @ppt/api-client factories consumed by ppt-web for auth-/tenant-scoped
  // data. Kept explicit — the full api-client roster is used by other apps and
  // most roots are out of ppt-web's logout scope. Every factory listed here is
  // reached by a mounted ppt-web route group or feature page (verified: its
  // query hooks are imported from `@ppt/api-client` in ppt-web/src), so its
  // cache must be purged on logout. `notificationTriggerKeys` is the exact root
  // PR #2650 missed; the block below (community…layout) is the set that leaked
  // across sessions on a shared workstation until this row was completed.
  describe('consumed @ppt/api-client key factories', () => {
    const consumedApiClientFactories: Record<string, KeyFactory> = {
      meterKeys,
      messagingKeys,
      notificationTriggerKeys,
      personMonthKeys,
      reportKeys,
      // Mounted-route-group / feature-page domains previously missing from the
      // allow-list (this fix). `votingKeys` (root `voting`) is the live voting
      // factory — the allow-list's legacy `votes` root never matched it.
      communityKeys,
      // Community's building selector reads the org building list directly.
      buildingKeys,
      disputeKeys,
      iotKeys,
      outageKeys,
      leaseKeys,
      violationKeys,
      votingKeys,
      registryKeys,
      complianceKeys,
      esignatureKeys,
      myUnitsKeys,
      portfolioPerformanceKeys,
      templateKeys,
      integrationKeys,
      syndicationKeys,
      oauthGrantKeys,
      mfaKeys,
      layoutKeys,
      // Org members + unit residents (OrganizationMembersPage / UnitResidentsDialog)
      // and the per-user in-app notification inbox (NotificationInboxPage /
      // NotificationBell). Both are consumed only via generated hooks — ppt-web
      // never imports these `*Keys` factories by name — so the direct-import
      // lower-bound check below cannot see them; they are enumerated here
      // explicitly. Covers membersKeys' primary root `org-members`; its separate
      // `unit-residents` resident-list root is guarded in AuthContext.test.tsx.
      membersKeys,
      inboxKeys,
      // Resident dashboard RecentActivity reads `/announcements/published`
      // through `announcementKeys.published()`.
      announcementKeys,
      budgetKeys,
    };

    it.each(
      Object.entries(consumedApiClientFactories).map(([name, f]) => [name, displayRoot(f), f])
    )('covers %s (root "%s")', (name, _displayed, f) => {
      const root = rootOf(name as string, f as KeyFactory);
      expect(allowlist).toContain(root);
    });

    // Additive lower bound: any api-client `*Keys` factory ppt-web imports
    // *directly* in production must be enumerated above so its root is
    // provably purged on logout. The explicit map may legitimately contain
    // more (factories reached only transitively via generated hooks), but it
    // must never contain fewer than the set ppt-web imports by name — that gap
    // is how `personMonthKeys` slipped through uncovered.
    it('enumerates every api-client *Keys factory imported directly by ppt-web production code', () => {
      // Non-empty guard so a broken/renamed glob can't vacuously pass.
      expect(directlyImportedApiClientKeyFactories.size).toBeGreaterThan(0);
      const listed = new Set(Object.keys(consumedApiClientFactories));
      const unlisted = [...directlyImportedApiClientKeyFactories]
        .filter((name) => !listed.has(name))
        .sort();
      expect(
        unlisted,
        'api-client key factories imported by ppt-web production code but missing from ' +
          `consumedApiClientFactories (logout-purge coverage unenforced): ${unlisted.join(', ')}`
      ).toEqual([]);
    });
  });

  // Ad-hoc raw-string query roots used inline in feature hooks / page-level
  // invalidations. These bypass every `*Keys` factory, so the factory-derived
  // checks above cannot see them — yet they are still auth-/tenant-scoped roots
  // that must be purged on logout. This block catches the exact drift class that
  // let the workflow-automation execution cache (`execution-logs` /
  // `execution-stats`, keyed by `orgId`) survive logout while the allow-list
  // carried only the mismatched camelCase `executionLogs` / `executionStats`.
  describe('inline raw-string query roots (auto-discovered)', () => {
    // Guard against a silently-empty scan (moved tree / typo'd glob) vacuously
    // passing with zero coverage.
    it('discovers at least one inline query root', () => {
      expect(inlineQueryKeyRoots.size).toBeGreaterThan(0);
    });

    it.each([...inlineQueryKeyRoots].sort().map((root) => [root]))(
      'covers inline queryKey root "%s"',
      (root) => {
        expect(allowlist).toContain(root);
      }
    );
  });

  it('has no duplicate roots', () => {
    expect(allowlist.size).toBe(AUTHED_QUERY_KEY_ROOTS.length);
  });
});

// ============================================================================
// useQuery call-site coverage (the vector this task audits)
// ============================================================================

/**
 * The checks above approach coverage from the *factory* side (every `*Keys`
 * factory root must be allow-listed) and from the *inline-string* side (every
 * `queryKey: ['literal', …]` root must be allow-listed). Both have a blind spot
 * that a real `useQuery` call site can slip through:
 *
 *   `useQuery({ queryKey: SESSIONS_QUERY_KEY, … })`  // SessionsPage
 *
 * where `SESSIONS_QUERY_KEY = ['auth', 'sessions']` is a *module-level const*,
 * not a string literal written at the call site and not a `*Keys` factory the
 * page imports. The inline-string regex (`queryKey:\s*\[\s*['"]…`) never fires
 * (there is no `[` after `queryKey:`), and no factory is imported, so this
 * tenant-scoped `auth` cache is purged on logout *only because* a human
 * remembered to add `'auth'` to the allow-list by hand — nothing enforced it.
 *
 * This block closes that gap by auditing the allow-list directly against the
 * `useQuery` / `useInfiniteQuery` / `useSuspenseQuery` call sites in ppt-web
 * production code: it extracts each call's `queryKey` first segment, *resolves*
 * it to a root string (string literal → the literal; `*Keys`/`queryKeys.<group>`
 * factory reference → the factory's `all[0]`; bare module const → the const's
 * array literal, resolved recursively), and asserts the root is allow-listed.
 * A root that cannot be resolved fails loudly so a new, unanalysable call-site
 * shape forces the resolver (and a human) to extend coverage rather than
 * silently passing.
 *
 * @see Issue #712 / PR #3706 — logout cache-purge allow-list
 */

/**
 * Nested sub-factories that spread a parent factory's `all` and expose no `all`
 * of their own (so `isKeyFactory` excludes them). Their root is derived from the
 * parent factory at runtime — not hard-coded — so a parent-root rename can never
 * leave a stale literal here.
 */
const nestedFactoryRoots: Record<string, string> = {
  // `attachmentKeys.list(…)` → `[...messagingKeys.all, 'attachments', …]`
  attachmentKeys: messagingKeys.all[0],
};

/**
 * Every `*Keys` factory reachable from a ppt-web `useQuery` call site, keyed by
 * the identifier the call site uses. Combines the central `queryKeys` groups'
 * owners (resolved via the `queryKeys.<group>` branch below), the `@ppt/api-client`
 * factories imported above, and the auto-discovered feature-local factories.
 */
const knownFactories: Record<string, unknown> = {
  announcementKeys,
  budgetKeys,
  buildingKeys,
  communityKeys,
  complianceKeys,
  disputeKeys,
  esignatureKeys,
  inboxKeys,
  integrationKeys,
  iotKeys,
  layoutKeys,
  leaseKeys,
  membersKeys,
  messagingKeys,
  meterKeys,
  mfaKeys,
  myUnitsKeys,
  notificationTriggerKeys,
  oauthGrantKeys,
  outageKeys,
  personMonthKeys,
  portfolioPerformanceKeys,
  registryKeys,
  reportKeys,
  syndicationKeys,
  templateKeys,
  violationKeys,
  votingKeys,
  ...featureLocalFactories,
};

/**
 * Resolve a dotted `queryKey` first-segment expression (e.g. `budgetKeys.list`,
 * `queryKeys.accounting.invoices`, `SESSIONS_QUERY_KEY`) to its root string.
 * `source` is the module the expression lives in, used to resolve bare consts.
 * Returns `undefined` when the shape is not (yet) analysable.
 */
const resolveExprRoot = (source: string, expr: string, depth = 0): string | undefined => {
  if (depth > 4) return undefined;
  const head = expr.split('.')[0];

  // `queryKeys.<group>.…` → queryKeys[group].all[0]
  if (head === 'queryKeys') {
    const group = expr.split('.')[1];
    const factory = (queryKeys as Record<string, unknown>)[group];
    return isKeyFactory(factory) ? factory.all[0] : undefined;
  }

  // Nested sub-factory without its own `all` (e.g. attachmentKeys).
  if (head in nestedFactoryRoots) return nestedFactoryRoots[head];

  // A known `*Keys` factory → its own `all[0]`.
  const factory = knownFactories[head];
  if (isKeyFactory(factory)) return factory.all[0];

  // Otherwise treat `head` as a module-level const and resolve its definition.
  return resolveConstRoot(source, head, depth);
};

/**
 * Resolve a module-level `const <name> = …` whose value is a query-key array,
 * returning its first-segment root. Handles `['literal', …]` directly and
 * `[<ident>…]` / `<ident>…` by recursing through `resolveExprRoot`.
 */
const resolveConstRoot = (source: string, name: string, depth: number): string | undefined => {
  const def = new RegExp(`\\bconst\\s+${name}\\b[^=]*=\\s*([\\s\\S]{0,160}?);`).exec(source);
  if (!def) return undefined;
  const rhs = def[1];
  const literal = /^\s*\[\s*['"]([\w-]+)['"]/.exec(rhs);
  if (literal) return literal[1];
  const ident = /^\s*\[?\s*(?:\.\.\.\s*)?([A-Za-z_$][\w$.]*)/.exec(rhs);
  if (ident) return resolveExprRoot(source, ident[1], depth + 1);
  return undefined;
};

/**
 * Finds each `useQuery` / `useInfiniteQuery` / `useSuspenseQuery` call and
 * captures its `queryKey` first segment — either a string literal (group 2) or
 * a factory/const expression (group 3). The bounded lazy gap stops the match at
 * the call's own `queryKey`, and `[<(]` tolerates an explicit generic arg
 * (`useQuery<T>({…})`) while never matching `useQueryClient(`.
 */
const USE_QUERY_SITE_RE =
  /use(?:Infinite|Suspense)?Query\s*[<(][\s\S]{0,600}?queryKey:\s*\[?\s*(?:\.\.\.\s*)?(?:(['"])([\w-]+)\1|([A-Za-z_$][\w$.]*))/g;

interface UseQuerySite {
  file: string;
  expr: string;
  root: string | undefined;
}

const useQuerySites: UseQuerySite[] = [];
for (const [path, source] of Object.entries(ppptWebSources)) {
  if (/\.(test|spec)\.tsx?$/.test(path)) continue; // production modules only
  for (const m of source.matchAll(USE_QUERY_SITE_RE)) {
    const file = path.replace(/^\.\.\//, '');
    if (m[2] !== undefined) {
      useQuerySites.push({ file, expr: m[2], root: m[2] });
    } else {
      const expr = m[3];
      useQuerySites.push({ file, expr, root: resolveExprRoot(source, expr) });
    }
  }
}

describe('AUTHED_QUERY_KEY_ROOTS vs. useQuery call sites', () => {
  // Guard against a silently-empty scan (moved tree / broken glob / regex drift)
  // vacuously passing with zero coverage — and anchor the exact blind-spot shape
  // this audit targets: a bare module-const queryKey (SessionsPage) that neither
  // the inline-string nor the factory-derived checks can see.
  it('discovers useQuery call sites, including a bare module-const queryKey', () => {
    expect(useQuerySites.length).toBeGreaterThan(0);
    expect(
      useQuerySites.some((s) => s.expr === 'SESSIONS_QUERY_KEY'),
      'expected to find the SessionsPage `queryKey: SESSIONS_QUERY_KEY` call site — ' +
        'the const-reference shape this audit exists to cover'
    ).toBe(true);
  });

  // Every discovered call site must resolve to a concrete root. An unresolved
  // site means a new queryKey shape the resolver can't analyse — extend the
  // resolver (and, if its root is new, the allow-list) rather than let coverage
  // silently lapse.
  it('resolves every useQuery queryKey to a root', () => {
    const unresolved = useQuerySites
      .filter((s) => s.root === undefined)
      .map((s) => `${s.file}: ${s.expr}`)
      .sort();
    expect(
      unresolved,
      'useQuery call sites whose queryKey root could not be resolved ' +
        `(extend the resolver in queryKeys.test.ts): ${unresolved.join('; ')}`
    ).toEqual([]);
  });

  // The core assertion: every resolvable root reached by a real useQuery call
  // site is purged on logout. Deduped to unique roots so the row count tracks
  // distinct caches, not call-site volume.
  const resolvedRoots = [
    ...new Set(useQuerySites.map((s) => s.root).filter((r): r is string => r !== undefined)),
  ].sort();

  it.each(resolvedRoots.map((root) => [root]))('purges useQuery root "%s" on logout', (root) => {
    expect(allowlist).toContain(root);
  });
});

describe('AUTHED_QUERY_KEY_ROOTS — notification preferences', () => {
  it('covers the per-user notification-preferences cache root', () => {
    expect(AUTHED_QUERY_KEY_ROOTS as readonly string[]).toContain(NOTIFICATION_PREFERENCES_KEY[0]);
  });
});

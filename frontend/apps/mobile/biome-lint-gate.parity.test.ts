/**
 * CI-parity guard for the mobile Biome lint gate (issues #3584 / #3994).
 *
 * Sibling of the static `biome-lint-gate.test.ts`. That suite reads the
 * committed `biome.json` and asserts the severity *strings* are `error`.
 * This suite asserts the gate's observable *behaviour*: it feeds a deliberate
 * violation of each rule PR #3994 flipped back to `error` through the real
 * Biome binary — exactly the command CI's lint job runs (`pnpm check` ==
 * `biome check .` with cwd `frontend/`) — and asserts the gate FAILS
 * (non-zero exit).
 *
 * Why both guards exist: the string check can pass while the gate is silently
 * warn-only again. A refactor could, for example, stop the nested
 * `apps/mobile/biome.json` from being applied (wrong `extends`/`includes`,
 * a moved file tree, a Biome upgrade that changes config resolution), or the
 * `pnpm check` invocation could lose its error-on-violation behaviour. In any
 * of those cases the severity string still reads `"error"` but a real
 * violation no longer fails CI. This test catches that class: under warn-only
 * `biome check` exits 0 ("Found N warning"); under `error` it exits non-zero
 * ("Found N error"). The non-zero exit IS the parity signal.
 *
 * Regression proof (what makes this a real guard, not a tautology): flip
 * either rule in `apps/mobile/biome.json` back to `"warn"` and this test goes
 * red — the deliberate violation then exits 0. Verified manually before
 * landing (see PR body).
 *
 * The fixtures are written to a unique temp dir *under* `apps/mobile/src/` so
 * Biome's nested-config resolution applies `apps/mobile/biome.json` to them
 * (identical to how CI's `biome check .` resolves config per file), then
 * removed. Nothing is left on disk for the real gate to scan.
 */

import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';

/** `frontend/apps/mobile` -> `frontend` (the dir CI runs `pnpm check` in). */
const FRONTEND_ROOT = join(__dirname, '..', '..');
const BIOME_BIN = join(FRONTEND_ROOT, 'node_modules', '.bin', 'biome');
const MOBILE_SRC = join(__dirname, 'src');

/**
 * One deliberate violation per rule PR #3994 promoted back to `error`. Each
 * snippet is Biome-formatter-clean (single quotes, 2-space indent, semicolons)
 * so the ONLY diagnostic is the lint rule under test — not a formatting error.
 */
const VIOLATIONS: ReadonlyArray<{ rule: string; filename: string; code: string }> = [
  {
    rule: 'useExhaustiveDependencies',
    filename: 'missing-dep.tsx',
    // `value` is read inside the effect but omitted from the dependency array.
    code: [
      "import { useEffect } from 'react';",
      '',
      'export function Bad({ value }: { value: number }) {',
      '  useEffect(() => {',
      '    console.log(value);',
      '  }, []);',
      '  return null;',
      '}',
      '',
    ].join('\n'),
  },
  {
    rule: 'useHookAtTopLevel',
    filename: 'conditional-hook.tsx',
    // Hook called conditionally — rules-of-hooks violation (runtime-crash class).
    code: [
      "import { useEffect } from 'react';",
      '',
      'export function Bad({ cond }: { cond: boolean }) {',
      '  if (cond) {',
      '    useEffect(() => {}, []);',
      '  }',
      '  return null;',
      '}',
      '',
    ].join('\n'),
  },
];

function runBiomeCheck(absPath: string): { status: number | null; output: string } {
  // Mirror CI exactly: `biome check <path>` with cwd = frontend/. Passing a
  // single path (instead of `.`) scopes the run to the fixture while keeping
  // Biome's config discovery identical to the real gate.
  const rel = relative(FRONTEND_ROOT, absPath);
  try {
    const stdout = execFileSync(BIOME_BIN, ['check', rel], {
      cwd: FRONTEND_ROOT,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    return { status: 0, output: stdout };
  } catch (err) {
    const e = err as { status?: number | null; stdout?: string; stderr?: string };
    return { status: e.status ?? null, output: `${e.stdout ?? ''}${e.stderr ?? ''}` };
  }
}

describe('mobile biome lint gate — CI parity (issues #3584 / #3994)', () => {
  it('has the Biome binary the CI gate uses', () => {
    expect(existsSync(BIOME_BIN)).toBe(true);
  });

  it.each(VIOLATIONS)(
    'fails the gate on a deliberate $rule violation (not warn-only)',
    ({ rule, filename, code }) => {
      const dir = mkdtempSync(join(MOBILE_SRC, '__biome_parity_fixture__'));
      const file = join(dir, filename);
      try {
        writeFileSync(file, code, 'utf8');
        const { status, output } = runBiomeCheck(file);

        // Primary parity assertion: the gate must FAIL. Under a silent regress
        // to warn-only, `biome check` would exit 0 and this flips red.
        expect(status).not.toBe(0);
        // The violation reached the intended rule (config was actually applied).
        expect(output).toContain(rule);
        // And it was reported as an error, not a warning — the error/warn
        // distinction is the whole point of the #3994 flip-back.
        expect(output).toMatch(/Found \d+ error/);
      } finally {
        rmSync(dir, { recursive: true, force: true });
      }
    }
  );
});

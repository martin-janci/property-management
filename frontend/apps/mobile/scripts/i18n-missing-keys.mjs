#!/usr/bin/env node
/**
 * Report i18n keys used via `t('...')` / `i18n.t('...')` in mobile `src/`
 * that are missing from the en and sk locale files.
 *
 * Usage: node scripts/i18n-missing-keys.mjs [--json]
 * Exits 1 when any key is missing (so it can be used as a check).
 *
 * Only static string-literal keys are checked; template literals and
 * dynamic keys are skipped. Plural keys (`key_one`/`key_other`) count as
 * present for `key`.
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = join(root, 'src');
const LOCALES = ['en', 'sk'];

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) {
      if (name === 'node_modules' || name === '__mocks__') continue;
      walk(p, out);
    } else if (/\.(ts|tsx)$/.test(name) && !/\.(test|spec)\.tsx?$/.test(name)) {
      out.push(p);
    }
  }
  return out;
}

function flatten(obj, prefix = '', out = new Set()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === 'object') flatten(v, key, out);
    else out.add(key);
  }
  return out;
}

function hasKey(set, key) {
  if (set.has(key)) return true;
  return ['_one', '_other', '_few', '_many', '_zero', '_two'].some((s) => set.has(key + s));
}

// \bt( 'key'  — matches t(, i18n.t(, i18next.t(; key must look like a dotted path.
const CALL_RE = /(?<![\w$])(?:i18n(?:ext)?\.)?t\(\s*(['"])([A-Za-z][\w-]*(?:\.[\w-]+)+)\1/g;

const used = new Map(); // key -> [file:line]
for (const file of walk(srcDir)) {
  const text = readFileSync(file, 'utf8');
  // Files that define their own prefixing `t` wrapper (e.g. voice/VoiceCommands.ts
  // maps t('x') -> i18n.t('voice.x')) can't be checked by literal key.
  if (/^(?:export\s+)?(?:function\s+t\s*\(|const\s+t\s*=)/m.test(text)) continue;
  for (const m of text.matchAll(CALL_RE)) {
    const line = text.slice(0, m.index).split('\n').length;
    const loc = `${relative(root, file)}:${line}`;
    const arr = used.get(m[2]) ?? [];
    arr.push(loc);
    used.set(m[2], arr);
  }
}

const report = {};
let missingTotal = 0;
for (const loc of LOCALES) {
  const keys = flatten(JSON.parse(readFileSync(join(srcDir, 'locales', `${loc}.json`), 'utf8')));
  const missing = [...used.keys()].filter((k) => !hasKey(keys, k)).sort();
  report[loc] = missing.map((k) => ({ key: k, usedAt: used.get(k) }));
  missingTotal += missing.length;
}

if (process.argv.includes('--json')) {
  console.log(JSON.stringify(report, null, 2));
} else {
  for (const loc of LOCALES) {
    console.log(`\n[${loc}] ${report[loc].length} missing key(s)`);
    for (const { key, usedAt } of report[loc]) console.log(`  ${key}  (${usedAt[0]})`);
  }
}
process.exit(missingTotal > 0 ? 1 : 0);

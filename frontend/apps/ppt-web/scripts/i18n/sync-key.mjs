#!/usr/bin/env node
/**
 * sync-key — apply one i18n key change to all six ppt-web locale bundles at once.
 *
 * Every UI fix that adds or renames a user-facing string otherwise means six
 * near-identical hand edits to `messages/{en,sk,cs,de,pl,hu}.json`, which is both
 * churn and a parity hazard (forget a file and the `localeLeafParity` guard goes
 * red). This CLI collapses that into one command and fills any locale you leave
 * untranslated with the `en` fallback string, so the parity invariants always
 * hold.
 *
 * Usage:
 *   node scripts/i18n/sync-key.mjs set <dotted.key> --en "English" [--sk "…"] [--cs "…"] \
 *        [--de "…"] [--pl "…"] [--hu "…"]
 *   node scripts/i18n/sync-key.mjs remove <dotted.key>
 *   node scripts/i18n/sync-key.mjs --help
 *
 * `--en` is required for `set` (it is the i18next fallback). Locales left off are
 * filled with the en value; de/pl/hu are only written when they already carry the
 * key's top-level namespace.
 *
 * Also wired as `pnpm i18n:key …` from the ppt-web package.json.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { LOCALES, removeKeyAcrossBundles, upsertKeyAcrossBundles } from './locale-sync.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const MESSAGES_DIR = resolve(HERE, '../../messages');

const USAGE = `sync-key — apply one i18n key to all six ppt-web locale bundles.

Usage:
  node scripts/i18n/sync-key.mjs set <dotted.key> --en "English" [--sk "…"] [--cs "…"] [--de "…"] [--pl "…"] [--hu "…"]
  node scripts/i18n/sync-key.mjs remove <dotted.key>

Options:
  --en/--sk/--cs/--de/--pl/--hu   translation for that locale (set mode; --en required)
  -h, --help                      show this help
`;

function fail(message) {
  process.stderr.write(`sync-key: ${message}\n\n${USAGE}`);
  process.exit(1);
}

function bundlePath(locale) {
  return resolve(MESSAGES_DIR, `${locale}.json`);
}

function readBundles() {
  const bundles = {};
  for (const locale of LOCALES) {
    bundles[locale] = JSON.parse(readFileSync(bundlePath(locale), 'utf8'));
  }
  return bundles;
}

function writeBundles(bundles) {
  const changed = [];
  for (const locale of LOCALES) {
    const path = bundlePath(locale);
    const before = readFileSync(path, 'utf8');
    const after = `${JSON.stringify(bundles[locale], null, 2)}\n`;
    if (after !== before) {
      writeFileSync(path, after);
      changed.push(locale);
    }
  }
  return changed;
}

/** Parse `--en value --sk value …` into a locale->string map. */
function parseTranslations(args) {
  const translations = {};
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (!arg.startsWith('--')) {
      fail(`unexpected argument "${arg}"`);
    }
    const locale = arg.slice(2);
    if (!LOCALES.includes(locale)) {
      fail(
        `unknown locale flag "${arg}" (expected one of ${LOCALES.map((l) => `--${l}`).join(', ')})`
      );
    }
    const value = args[i + 1];
    if (value === undefined || value.startsWith('--')) {
      fail(`flag "${arg}" needs a value`);
    }
    translations[locale] = value;
    i += 1;
  }
  return translations;
}

function main(argv) {
  const args = argv.slice(2);
  if (args.length === 0 || args[0] === '-h' || args[0] === '--help') {
    process.stdout.write(USAGE);
    process.exit(args.length === 0 ? 1 : 0);
  }

  const [command, key, ...rest] = args;
  if (!key || key.startsWith('--')) {
    fail(`command "${command}" needs a <dotted.key> argument`);
  }

  const bundles = readBundles();
  let next;
  if (command === 'set') {
    const translations = parseTranslations(rest);
    try {
      next = upsertKeyAcrossBundles(bundles, key, translations);
    } catch (error) {
      fail(error.message);
    }
  } else if (command === 'remove') {
    if (rest.length > 0) {
      fail(`"remove" takes no translation flags (got ${rest.join(' ')})`);
    }
    try {
      next = removeKeyAcrossBundles(bundles, key);
    } catch (error) {
      fail(error.message);
    }
  } else {
    fail(`unknown command "${command}" (expected "set" or "remove")`);
  }

  const changed = writeBundles(next);
  if (changed.length === 0) {
    process.stdout.write(`sync-key: no change — "${key}" already in sync across all bundles\n`);
  } else {
    process.stdout.write(`sync-key: ${command} "${key}" -> updated ${changed.join(', ')}\n`);
  }
}

main(process.argv);

/**
 * Locale-bundle sync core (pure, no I/O).
 *
 * The six `messages/{en,sk,cs,de,pl,hu}.json` bundles are edited *identically*
 * on almost every UI change — a single new key lands in all six files at once
 * (confirmed: 24 of the last 25 `messages/` commits touched all six bundles).
 * Done by hand this is both churn (six near-identical edits) and a correctness
 * hazard: forget one file, or punch a leaf hole in a namespace a locale carries,
 * and the `localeLeafParity` / `localeNamespaceParity` guards go red (or, worse,
 * a merge-train conflict silently drops a subtree — see the comments in those
 * tests).
 *
 * This module factors the bundle manipulation into pure, testable functions so
 * the `sync-key.mjs` CLI (and any future codegen) can apply one logical change
 * to all six bundles consistently, defaulting any locale left untranslated to
 * the `en` fallback string so the parity invariants always hold.
 *
 * Pure — operates on in-memory objects, never touches the filesystem. All
 * mutations return new objects; inputs are not modified.
 */

/** The six shipped locales, en first (the i18next `fallbackLng`). */
export const LOCALES = ['en', 'sk', 'cs', 'de', 'pl', 'hu'];

/** The fallback locale every other bundle resolves against at runtime. */
export const FALLBACK_LOCALE = 'en';

/** Split a dotted key path (`a.b.c`) into segments, rejecting malformed input. */
export function splitPath(dottedKey) {
  if (typeof dottedKey !== 'string' || dottedKey.length === 0) {
    throw new Error('key path must be a non-empty string');
  }
  const segments = dottedKey.split('.');
  if (segments.some((segment) => segment.length === 0)) {
    throw new Error(`malformed key path: "${dottedKey}" (empty segment)`);
  }
  return segments;
}

function isPlainObject(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

/** Read the leaf at `dottedKey`, or `undefined` if any segment is missing. */
export function getLeaf(bundle, dottedKey) {
  let node = bundle;
  for (const segment of splitPath(dottedKey)) {
    if (!isPlainObject(node) || !(segment in node)) {
      return undefined;
    }
    node = node[segment];
  }
  return node;
}

/**
 * Return a deep copy of `bundle` with `dottedKey` set to `value`. Intermediate
 * objects are created as needed. Throws if an intermediate segment already
 * holds a non-object leaf (that would silently clobber an existing string key).
 */
export function setLeaf(bundle, dottedKey, value) {
  const segments = splitPath(dottedKey);
  const root = structuredClone(bundle ?? {});
  let node = root;
  for (let i = 0; i < segments.length - 1; i += 1) {
    const segment = segments[i];
    if (!(segment in node)) {
      node[segment] = {};
    } else if (!isPlainObject(node[segment])) {
      throw new Error(
        `cannot set "${dottedKey}": "${segments.slice(0, i + 1).join('.')}" is already a leaf value`
      );
    }
    node = node[segment];
  }
  node[segments[segments.length - 1]] = value;
  return root;
}

/**
 * Return a deep copy of `bundle` with `dottedKey` removed. Parent objects left
 * empty by the removal are pruned. A path that does not exist is a no-op (the
 * clone is returned unchanged).
 */
export function removeLeaf(bundle, dottedKey) {
  const segments = splitPath(dottedKey);
  const root = structuredClone(bundle ?? {});
  // Walk down, remembering each node so we can prune empties on the way back up.
  const chain = [root];
  let node = root;
  for (let i = 0; i < segments.length - 1; i += 1) {
    const next = node[segments[i]];
    if (!isPlainObject(next)) {
      return root; // path absent — nothing to remove
    }
    node = next;
    chain.push(node);
  }
  const leafKey = segments[segments.length - 1];
  if (!(leafKey in node)) {
    return root;
  }
  delete node[leafKey];
  // Prune now-empty parents, deepest first (but never delete the root itself).
  for (let i = chain.length - 1; i >= 1; i -= 1) {
    if (Object.keys(chain[i]).length === 0) {
      delete chain[i - 1][segments[i - 1]];
    } else {
      break;
    }
  }
  return root;
}

/**
 * Apply one logical upsert to every bundle.
 *
 * @param {Record<string, object>} bundles  locale -> bundle object (all six).
 * @param {string} dottedKey                e.g. `faults.card.retryLabel`.
 * @param {Record<string, string>} translations  locale -> string. `en` is
 *   required (it is the fallback). Any locale omitted from `translations` is
 *   filled with the `en` value so leaf parity always holds; de/pl/hu are only
 *   filled when they already carry the key's top-level namespace (so a
 *   partially-translated locale stays partial by whole namespace, matching the
 *   `localeLeafParity` NO-GAP invariant).
 * @returns {Record<string, object>} new bundles map (inputs untouched).
 */
export function upsertKeyAcrossBundles(bundles, dottedKey, translations) {
  const namespace = splitPath(dottedKey)[0];
  if (typeof translations?.[FALLBACK_LOCALE] !== 'string') {
    throw new Error(`upsert of "${dottedKey}" requires an "${FALLBACK_LOCALE}" translation`);
  }
  const result = {};
  for (const locale of LOCALES) {
    const bundle = bundles[locale];
    if (!isPlainObject(bundle)) {
      throw new Error(`missing or invalid bundle for locale "${locale}"`);
    }
    const carriesNamespace = namespace in bundle;
    const isPartial = locale !== FALLBACK_LOCALE && locale !== 'sk' && locale !== 'cs';
    // en/sk/cs are full-parity locales: always written. de/pl/hu only when they
    // already carry the namespace (don't newly introduce a namespace for them).
    if (isPartial && !carriesNamespace) {
      result[locale] = structuredClone(bundle);
      continue;
    }
    const value =
      typeof translations[locale] === 'string'
        ? translations[locale]
        : translations[FALLBACK_LOCALE];
    result[locale] = setLeaf(bundle, dottedKey, value);
  }
  return result;
}

/** Apply one logical removal to every bundle. */
export function removeKeyAcrossBundles(bundles, dottedKey) {
  const result = {};
  for (const locale of LOCALES) {
    const bundle = bundles[locale];
    if (!isPlainObject(bundle)) {
      throw new Error(`missing or invalid bundle for locale "${locale}"`);
    }
    result[locale] = removeLeaf(bundle, dottedKey);
  }
  return result;
}

/// <reference types="vitest/globals" />
/**
 * Unit tests for the locale-sync helper core (`scripts/i18n/locale-sync.mjs`).
 *
 * The helper exists to collapse the six-file `messages/*.json` edit that every
 * UI string change otherwise requires into one operation, while preserving the
 * parity invariants locked by `localeNamespaceParity` / `localeLeafParity`.
 * These tests pin that behaviour: en-default fill, partial-locale namespace
 * handling, immutability, and empty-parent pruning on removal.
 */

import {
  FALLBACK_LOCALE,
  getLeaf,
  LOCALES,
  removeKeyAcrossBundles,
  removeLeaf,
  setLeaf,
  splitPath,
  upsertKeyAcrossBundles,
} from '../../scripts/i18n/locale-sync.mjs';

function sixBundles() {
  return {
    en: { faults: { title: 'Faults' } },
    sk: { faults: { title: 'Poruchy' } },
    cs: { faults: { title: 'Poruchy' } },
    // de/pl/hu deliberately do NOT carry the `voting` namespace below, but DO
    // carry `faults`, so we can assert the partial-locale rule both ways.
    de: { faults: { title: 'Störungen' } },
    pl: { faults: { title: 'Usterki' } },
    hu: { faults: { title: 'Hibák' } },
  };
}

describe('splitPath', () => {
  it('splits a dotted key', () => {
    expect(splitPath('a.b.c')).toEqual(['a', 'b', 'c']);
  });

  it('rejects empty / malformed paths', () => {
    expect(() => splitPath('')).toThrow();
    expect(() => splitPath('a..b')).toThrow();
    // @ts-expect-error — runtime guard for non-string input
    expect(() => splitPath(undefined)).toThrow();
  });
});

describe('getLeaf / setLeaf', () => {
  it('reads an existing leaf and returns undefined for a missing path', () => {
    const bundle = { faults: { title: 'Faults' } };
    expect(getLeaf(bundle, 'faults.title')).toBe('Faults');
    expect(getLeaf(bundle, 'faults.missing')).toBeUndefined();
    expect(getLeaf(bundle, 'nope.nope')).toBeUndefined();
  });

  it('sets a nested leaf without mutating the input', () => {
    const bundle = { faults: { title: 'Faults' } };
    const next = setLeaf(bundle, 'faults.card.retry', 'Retry');
    expect(getLeaf(next, 'faults.card.retry')).toBe('Retry');
    expect(getLeaf(next, 'faults.title')).toBe('Faults');
    // original untouched
    expect(getLeaf(bundle, 'faults.card.retry')).toBeUndefined();
  });

  it('refuses to clobber an existing string with a sub-object', () => {
    const bundle = { faults: { title: 'Faults' } };
    expect(() => setLeaf(bundle, 'faults.title.deeper', 'x')).toThrow();
  });
});

describe('removeLeaf', () => {
  it('removes a leaf and prunes now-empty parents', () => {
    const bundle = { faults: { card: { retry: 'Retry' } }, other: { keep: '1' } };
    const next = removeLeaf(bundle, 'faults.card.retry');
    expect(getLeaf(next, 'faults.card.retry')).toBeUndefined();
    // the empty faults.card and faults parents are pruned
    expect('faults' in next).toBe(false);
    // unrelated namespace is preserved
    expect(getLeaf(next, 'other.keep')).toBe('1');
  });

  it('keeps siblings when pruning', () => {
    const bundle = { faults: { card: { retry: 'Retry', title: 'T' } } };
    const next = removeLeaf(bundle, 'faults.card.retry');
    expect(getLeaf(next, 'faults.card.title')).toBe('T');
  });

  it('is a no-op for an absent path', () => {
    const bundle = { faults: { title: 'Faults' } };
    const next = removeLeaf(bundle, 'faults.card.retry');
    expect(next).toEqual(bundle);
  });
});

describe('upsertKeyAcrossBundles', () => {
  it('writes the key to all six bundles, defaulting omitted locales to en', () => {
    const next = upsertKeyAcrossBundles(sixBundles(), 'faults.card.retry', {
      en: 'Retry',
      sk: 'Skúsiť znova',
    });
    expect(getLeaf(next.en, 'faults.card.retry')).toBe('Retry');
    expect(getLeaf(next.sk, 'faults.card.retry')).toBe('Skúsiť znova');
    // cs/de/pl/hu omitted -> en fallback, all carry the `faults` namespace
    for (const locale of ['cs', 'de', 'pl', 'hu']) {
      expect(getLeaf(next[locale], 'faults.card.retry')).toBe('Retry');
    }
  });

  it('does not introduce a brand-new namespace into de/pl/hu', () => {
    const next = upsertKeyAcrossBundles(sixBundles(), 'voting.quorum.label', {
      en: 'Quorum',
    });
    // en/sk/cs are full-parity locales -> they gain the namespace
    for (const locale of ['en', 'sk', 'cs']) {
      expect(getLeaf(next[locale], 'voting.quorum.label')).toBe('Quorum');
    }
    // de/pl/hu did not carry `voting` -> left untouched (stay partial by namespace)
    for (const locale of ['de', 'pl', 'hu']) {
      expect('voting' in next[locale]).toBe(false);
    }
  });

  it('does fill de/pl/hu when they already carry the namespace', () => {
    const next = upsertKeyAcrossBundles(sixBundles(), 'faults.card.retry', { en: 'Retry' });
    for (const locale of ['de', 'pl', 'hu']) {
      expect(getLeaf(next[locale], 'faults.card.retry')).toBe('Retry');
    }
  });

  it('requires an en translation', () => {
    expect(() => upsertKeyAcrossBundles(sixBundles(), 'faults.card.retry', { sk: 'x' })).toThrow();
  });

  it('does not mutate the input bundles', () => {
    const bundles = sixBundles();
    upsertKeyAcrossBundles(bundles, 'faults.card.retry', { en: 'Retry' });
    expect(getLeaf(bundles.en, 'faults.card.retry')).toBeUndefined();
  });

  it('covers exactly the six shipped locales with en as the fallback', () => {
    expect([...LOCALES].sort()).toEqual(['cs', 'de', 'en', 'hu', 'pl', 'sk']);
    expect(FALLBACK_LOCALE).toBe('en');
  });
});

describe('removeKeyAcrossBundles', () => {
  it('removes the key from every bundle that carries it', () => {
    const seeded = upsertKeyAcrossBundles(sixBundles(), 'faults.card.retry', { en: 'Retry' });
    const next = removeKeyAcrossBundles(seeded, 'faults.card.retry');
    for (const locale of LOCALES) {
      expect(getLeaf(next[locale], 'faults.card.retry')).toBeUndefined();
    }
  });
});

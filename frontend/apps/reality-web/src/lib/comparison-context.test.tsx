/**
 * Regression tests for localStorage rehydration in ComparisonProvider
 * (reality-web).
 *
 * Bug (`code-review-reality-web-comparison-parse-shape`): the mount effect did
 * `JSON.parse(localStorage)` inside a try/catch and fed the result straight
 * into state. `JSON.parse` only rejects malformed JSON — a tampered or corrupt
 * stored value that is still valid JSON (`{}`, `"x"`, `42`, `null`, `[{}]`)
 * parsed fine, became the `listings` state, and then the first consumer that
 * ran an array op (`isInComparison` → `listings.some(...)`) threw a TypeError
 * and crashed the whole provider subtree.
 *
 * These render the REAL `ComparisonProvider` with various tampered values
 * seeded into localStorage and assert the provider rehydrates gracefully
 * (usable subset, or empty) instead of throwing.
 */
/// <reference types="vitest/globals" />

import type { ListingSummary } from '@ppt/reality-api-client';
import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ComparisonProvider,
  hasStorage,
  readStoredListings,
  useComparison,
  writeStoredListings,
} from './comparison-context';

const STORAGE_KEY = 'ppt-comparison';

function makeListing(id: string): ListingSummary {
  // Only `id` is exercised by the context; the rest is filler to satisfy the type.
  return { id, title: `Listing ${id}`, slug: id } as unknown as ListingSummary;
}

function Probe() {
  const { listings, isInComparison } = useComparison();
  return (
    <div>
      <span data-testid="count">{listings.length}</span>
      {/* Exercises `listings.some(...)` — the op that threw before the fix. */}
      <span data-testid="has">{isInComparison('x') ? 'yes' : 'no'}</span>
    </div>
  );
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe('ComparisonProvider — tampered localStorage rehydration', () => {
  // Valid JSON that is NOT an array of listings — the shapes that slipped past
  // the old try/catch and crashed the provider.
  it.each([
    ['an object', '{"foo":"bar"}'],
    ['a string', '"not-an-array"'],
    ['a number', '42'],
    ['null', 'null'],
    ['a boolean', 'true'],
  ])('rehydrates to empty and does not throw when the stored value is %s', async (_label, raw) => {
    window.localStorage.setItem(STORAGE_KEY, raw);

    render(
      <ComparisonProvider>
        <Probe />
      </ComparisonProvider>
    );

    await waitFor(() => expect(screen.getByTestId('has').textContent).toBe('no'));
    expect(screen.getByTestId('count').textContent).toBe('0');
    // The unusable value is dropped.
    expect(window.localStorage.getItem(STORAGE_KEY)).toBeNull();
  });

  it('drops entries without a string id but keeps the valid ones', async () => {
    const mixed = JSON.stringify([makeListing('a'), {}, { id: 123 }, null, makeListing('b')]);
    window.localStorage.setItem(STORAGE_KEY, mixed);

    render(
      <ComparisonProvider>
        <Probe />
      </ComparisonProvider>
    );

    await waitFor(() => expect(screen.getByTestId('count').textContent).toBe('2'));
    expect(screen.getByTestId('has').textContent).toBe('no');
  });

  it('rehydrates a well-formed array unchanged', async () => {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify([makeListing('x'), makeListing('y')]));

    render(
      <ComparisonProvider>
        <Probe />
      </ComparisonProvider>
    );

    await waitFor(() => expect(screen.getByTestId('count').textContent).toBe('2'));
    // `isInComparison('x')` now finds the seeded listing.
    expect(screen.getByTestId('has').textContent).toBe('yes');
  });

  it('clears malformed (non-JSON) stored data without throwing', async () => {
    window.localStorage.setItem(STORAGE_KEY, '{not valid json');

    render(
      <ComparisonProvider>
        <Probe />
      </ComparisonProvider>
    );

    await waitFor(() => expect(screen.getByTestId('count').textContent).toBe('0'));
    expect(window.localStorage.getItem(STORAGE_KEY)).toBeNull();
  });
});

/**
 * Regression tests for storage *access* throwing
 * (`code-review-reality-web-cmp-ls-unchecked`): the mount effect only guarded
 * with `typeof window === 'undefined'` and called `localStorage.getItem`
 * *outside* its try/catch, while the persist effect called
 * `localStorage.setItem`/`removeItem` with no try/catch at all. But
 * `localStorage` access itself can throw a `SecurityError` even when `window`
 * exists — storage disabled, blocked cookies, or Safari private mode — and
 * `setItem` can throw `QuotaExceededError`. Any of those crashed the provider.
 *
 * The guarded storage access now lives in standalone helpers
 * (`hasStorage` / `readStoredListings` / `writeStoredListings`) so the
 * throw-on-access paths can be asserted deterministically — the React effects
 * that call them flush asynchronously, which makes the throw hard to observe
 * through the provider alone.
 */
function makeThrower(name: string) {
  return () => {
    throw new DOMException(`${name} blocked`, name);
  };
}

describe('readStoredListings — storage access throws', () => {
  it('returns [] and does not throw when getItem throws (storage disabled)', () => {
    vi.spyOn(window.localStorage, 'getItem').mockImplementation(makeThrower('SecurityError'));

    expect(() => readStoredListings()).not.toThrow();
    expect(readStoredListings()).toEqual([]);
  });

  it('returns [] when window.localStorage access itself throws', () => {
    const descriptor = Object.getOwnPropertyDescriptor(window, 'localStorage');
    Object.defineProperty(window, 'localStorage', {
      configurable: true,
      get: makeThrower('SecurityError'),
    });

    try {
      expect(hasStorage()).toBe(false);
      expect(() => readStoredListings()).not.toThrow();
      expect(readStoredListings()).toEqual([]);
    } finally {
      if (descriptor) Object.defineProperty(window, 'localStorage', descriptor);
    }
  });

  it('still reads a well-formed value when storage works', () => {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify([makeListing('a'), makeListing('b')]));
    expect(readStoredListings().map((l) => l.id)).toEqual(['a', 'b']);
  });
});

describe('writeStoredListings — storage access throws', () => {
  it('does not throw when setItem throws (quota exceeded)', () => {
    vi.spyOn(window.localStorage, 'setItem').mockImplementation(makeThrower('QuotaExceededError'));

    expect(() => writeStoredListings([makeListing('a')])).not.toThrow();
  });

  it('does not throw when removeItem throws on an empty write', () => {
    vi.spyOn(window.localStorage, 'removeItem').mockImplementation(makeThrower('SecurityError'));

    expect(() => writeStoredListings([])).not.toThrow();
  });

  it('persists a non-empty list and clears on empty when storage works', () => {
    writeStoredListings([makeListing('a')]);
    expect(window.localStorage.getItem(STORAGE_KEY)).not.toBeNull();

    writeStoredListings([]);
    expect(window.localStorage.getItem(STORAGE_KEY)).toBeNull();
  });
});

describe('ComparisonProvider — persist failure is non-fatal', () => {
  it('still updates state when the persist write fails (quota / disabled)', async () => {
    let api: ReturnType<typeof useComparison> | null = null;
    function Capture() {
      api = useComparison();
      return <span data-testid="count">{api.listings.length}</span>;
    }

    vi.spyOn(window.localStorage, 'setItem').mockImplementation(makeThrower('QuotaExceededError'));

    render(
      <ComparisonProvider>
        <Capture />
      </ComparisonProvider>
    );

    act(() => {
      api?.addToComparison(makeListing('a'));
    });

    await waitFor(() => expect(screen.getByTestId('count').textContent).toBe('1'));
  });
});

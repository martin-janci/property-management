/**
 * Property comparison context for Reality Portal.
 *
 * Epic 51 - Story 51.1: Add to Comparison
 */

'use client';

import type { ListingSummary } from '@ppt/reality-api-client';
import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';

export const MAX_COMPARISON_ITEMS = 4;
const STORAGE_KEY = 'ppt-comparison';

/**
 * Runtime shape guard for a persisted comparison entry.
 *
 * `JSON.parse` only rejects malformed JSON — a tampered or corrupt stored value
 * that is still valid JSON (e.g. `{}`, `"x"`, `42`, `null`, `[{}]`) parses fine
 * but is not an array of listings. Feeding that straight into state makes the
 * array operations downstream (`.some`, `.map`, `.filter`, `.length`) throw and
 * crash the provider. We only ever key off `id`, so an entry counts as usable
 * when it is an object carrying a string `id`.
 */
function isStoredListing(value: unknown): value is ListingSummary {
  return (
    typeof value === 'object' &&
    value !== null &&
    typeof (value as { id?: unknown }).id === 'string'
  );
}

/**
 * Parse a raw localStorage string into a safe listing array. Any malformed
 * value (bad JSON, non-array, or an array with unusable entries) degrades
 * gracefully to the usable subset — never throws.
 */
function parseStoredListings(raw: string): ListingSummary[] {
  const parsed: unknown = JSON.parse(raw);
  if (!Array.isArray(parsed)) {
    return [];
  }
  return parsed.filter(isStoredListing);
}

/**
 * True only when localStorage is actually usable.
 *
 * `typeof window === 'undefined'` (the previous guard) is NOT an availability
 * check: `window` is defined in every browser, but *accessing* `localStorage` —
 * or calling its methods — can throw a `SecurityError` when storage is disabled,
 * cookies are blocked, or the page runs in private mode. The property access
 * itself is wrapped so even that throw degrades to "no storage".
 *
 * Exported for direct unit testing (the React effects that use it flush
 * asynchronously, which makes a thrown-storage path hard to assert through the
 * provider alone).
 */
export function hasStorage(): boolean {
  try {
    return typeof window !== 'undefined' && typeof window.localStorage !== 'undefined';
  } catch {
    return false;
  }
}

/**
 * Read + validate the persisted comparison. Never throws: storage being
 * unavailable (disabled / private mode) or holding a malformed value both
 * degrade to an empty array.
 */
export function readStoredListings(): ListingSummary[] {
  if (!hasStorage()) return [];
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    return parseStoredListings(raw);
  } catch {
    // Storage access threw (disabled / private mode) or JSON was malformed —
    // start from an empty comparison.
    return [];
  }
}

/**
 * Persist the comparison, or clear the stored entry when empty. Never throws:
 * a full quota (`QuotaExceededError`) or disabled storage is non-fatal — the
 * comparison simply won't survive a reload.
 */
export function writeStoredListings(listings: ListingSummary[]): void {
  if (!hasStorage()) return;
  try {
    if (listings.length > 0) {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(listings));
    } else {
      window.localStorage.removeItem(STORAGE_KEY);
    }
  } catch {
    // Quota exceeded / storage disabled — best-effort persistence only.
  }
}

interface ComparisonContextValue {
  listings: ListingSummary[];
  isInComparison: (listingId: string) => boolean;
  addToComparison: (listing: ListingSummary) => boolean;
  removeFromComparison: (listingId: string) => void;
  clearComparison: () => void;
  canAddMore: boolean;
  shareUrl: string | null;
  generateShareUrl: () => string;
}

const ComparisonContext = createContext<ComparisonContextValue | null>(null);

export function ComparisonProvider({ children }: { children: React.ReactNode }) {
  const [listings, setListings] = useState<ListingSummary[]>([]);
  const [shareUrl, setShareUrl] = useState<string | null>(null);
  // Ref to track current listings for synchronous access in addToComparison
  const listingsRef = useRef<ListingSummary[]>([]);

  // Load from localStorage on mount. `readStoredListings` is SSR-safe and never
  // throws (handles storage being disabled/blocked and malformed values).
  useEffect(() => {
    const parsed = readStoredListings();
    if (parsed.length > 0) {
      setListings(parsed);
    }
  }, []);

  // Save to localStorage when listings change. `writeStoredListings` is SSR-safe
  // and swallows quota/availability errors so a failed persist never crashes the
  // provider.
  useEffect(() => {
    // Keep ref in sync with state for synchronous access
    listingsRef.current = listings;

    writeStoredListings(listings);
    // Clear share URL when comparison changes
    setShareUrl(null);
  }, [listings]);

  const isInComparison = useCallback(
    (listingId: string) => {
      return listings.some((l) => l.id === listingId);
    },
    [listings]
  );

  const addToComparison = useCallback((listing: ListingSummary) => {
    // Use ref for synchronous check to determine return value
    const current = listingsRef.current;
    if (current.length >= MAX_COMPARISON_ITEMS) {
      return false;
    }
    if (current.some((l) => l.id === listing.id)) {
      return false;
    }
    // Update state (ref will be updated in useEffect)
    setListings((prev) => [...prev, listing]);
    return true;
  }, []);

  const removeFromComparison = useCallback((listingId: string) => {
    setListings((prev) => prev.filter((l) => l.id !== listingId));
  }, []);

  const clearComparison = useCallback(() => {
    setListings([]);
  }, []);

  const generateShareUrl = useCallback(() => {
    // Percent-encode each listing id before placing it in the query string so
    // an id carrying a URL-reserved character (`&`, `#`, `?`, `=`, space, …)
    // can't break the link or inject extra query parameters into the shared
    // `/compare?ids=...` URL. The comma delimiter stays literal: the `/compare`
    // page reads the already-decoded `searchParams.ids` and splits on `,`, so
    // encoding each segment round-trips back to the exact original id. Drop any
    // non-string/empty id defensively.
    const ids = listings
      .map((l) => l.id)
      .filter((id): id is string => typeof id === 'string' && id.length > 0)
      .map((id) => encodeURIComponent(id))
      .join(',');
    const baseUrl =
      typeof window !== 'undefined'
        ? window.location.origin
        : (process.env.NEXT_PUBLIC_APP_URL ?? '');
    const url = baseUrl ? `${baseUrl}/compare?ids=${ids}` : `/compare?ids=${ids}`;
    setShareUrl(url);
    return url;
  }, [listings]);

  const canAddMore = listings.length < MAX_COMPARISON_ITEMS;

  return (
    <ComparisonContext.Provider
      value={{
        listings,
        isInComparison,
        addToComparison,
        removeFromComparison,
        clearComparison,
        canAddMore,
        shareUrl,
        generateShareUrl,
      }}
    >
      {children}
    </ComparisonContext.Provider>
  );
}

export function useComparison() {
  const context = useContext(ComparisonContext);
  if (!context) {
    throw new Error('useComparison must be used within a ComparisonProvider');
  }
  return context;
}

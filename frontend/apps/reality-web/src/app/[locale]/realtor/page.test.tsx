/**
 * Realtor dashboard hub (UC-51) — "active listings" count regression.
 *
 * The hub greeting renders `listingsSummary` — worded "You have {count} active
 * listings." in every locale — from the `total` returned by `useMyListings`.
 * The query originally ran unfiltered (`useMyListings({ limit: 1 })`), so its
 * `total` counts listings of *every* status (draft, pending, sold, rented,
 * withdrawn), and the hub presented that grand total under an "active listings"
 * label. The fix scopes the query to `status: 'active'` so the number matches
 * the label.
 *
 * This test pins the active-status filter; it fails against the old unfiltered
 * call.
 */
/// <reference types="vitest/globals" />

import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import enMessages from '../../../../messages/en.json';

vi.mock('next-intl', () => {
  const makeT = (namespace: string) => {
    const node = namespace
      .split('.')
      .reduce<unknown>((acc, part) => (acc as Record<string, unknown>)?.[part], enMessages);
    const t = (key: string, values?: Record<string, unknown>) => {
      let str = (node as Record<string, string> | undefined)?.[key] ?? key;
      if (values) {
        for (const [k, v] of Object.entries(values)) {
          str = str.replace(new RegExp(`\\{${k}\\}`, 'g'), String(v));
        }
      }
      return str;
    };
    t.has = (key: string) => (node as Record<string, unknown> | undefined)?.[key] !== undefined;
    return t;
  };
  return {
    useLocale: () => 'en',
    useTranslations: (namespace: string) => makeT(namespace),
  };
});

const useMyListings = vi.fn();
vi.mock('@ppt/reality-api-client', () => ({
  useMyListings: (options?: unknown) => useMyListings(options),
}));

vi.mock('@/components/auth', () => ({
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));

vi.mock('@/lib/auth-context', () => ({
  useAuth: () => ({ user: { name: 'Jozef' } }),
}));

import RealtorPage from './page';

describe('RealtorPage — active listings count', () => {
  it('queries only active listings so the "active listings" summary count matches its label', () => {
    useMyListings.mockReturnValue({ data: { listings: [], total: 3 } });

    render(<RealtorPage />);

    // The count must come from an active-status-scoped query, not the unfiltered
    // all-status total that the "active listings" label would mislabel.
    expect(useMyListings).toHaveBeenCalledWith(
      expect.objectContaining({ status: 'active' })
    );

    // The summary shares its <p> with the greeting, so match the phrase as a
    // substring of that paragraph's text.
    expect(screen.getByText(/You have 3 active listings\./)).toBeInTheDocument();
  });
});

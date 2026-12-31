/**
 * Agency profile page — listings fetch error-branch regression test.
 *
 * The public /agency/[slug] page loads the agency via `useAgencyBySlug` (which
 * already has an isError branch) and then, in a secondary fetch, loads the
 * agency's active listings via `useAgencyListings`. Before the fix the page
 * destructured only `data` from that second query, so a failed listings fetch
 * (`isError`) left `listingsData` undefined and fell through to the empty state
 * — mislabelling a transport/server error as "No active listings." with no way
 * to retry.
 *
 * This test forces `useAgencyListings` into its error state while the agency
 * itself loads successfully, and asserts the section renders the shared
 * ErrorState (role="alert" + a retry affordance) rather than the misleading
 * empty-state copy. It fails against the data-only destructure and passes once
 * the page surfaces `isError` + `refetch`.
 */

import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import AgencyProfilePage from './page';

// Translations echo their key (namespace ignored). ErrorState reads the shared
// `states.*` catalog, so its retry button surfaces as the literal `retry`.
vi.mock('next-intl', () => ({
  useLocale: () => 'en',
  useTranslations: () => (key: string) => key,
}));

vi.mock('next/navigation', () => ({
  useParams: () => ({ slug: 'acme-reality' }),
}));

vi.mock('@/i18n/routing', () => ({
  Link: ({ children, ...props }: { children: React.ReactNode }) => <a {...props}>{children}</a>,
}));
vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));

const agency = {
  id: 'ag1',
  slug: 'acme-reality',
  name: 'Acme Reality',
};

const refetchListings = vi.fn();

vi.mock('@ppt/reality-api-client', () => ({
  // Agency itself loads fine — only the secondary listings fetch fails.
  useAgencyBySlug: () => ({ data: agency, isLoading: false, isError: false }),
  useRealtors: () => ({ data: [] }),
  useAgencyListings: () => ({ data: undefined, isError: true, refetch: refetchListings }),
}));

describe('AgencyProfilePage listings fetch failure', () => {
  it('renders an error state with a retry instead of the empty-state copy', () => {
    render(<AgencyProfilePage />);

    // ErrorState is role="alert" and exposes a retry button (states.retry).
    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'retry' })).toBeInTheDocument();

    // The misleading "no active listings" copy must NOT be shown on an error.
    expect(screen.queryByText('noListings')).not.toBeInTheDocument();
  });
});

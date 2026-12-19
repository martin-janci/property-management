/**
 * Agency Inquiries page — locale-aware internal links regression (UC-49.5).
 *
 * The received-inquiry rows linked to each listing with a raw `next/link`
 * `<Link href={`/listings/${id}`}>`. On the six-language portal next/link does
 * not know about the active locale, so with `localePrefix: 'as-needed'` the
 * link dropped the `/[locale]` segment: a Slovak/German agent on
 * `/de/agency/inquiries` was bumped back to the default locale when following a
 * listing link. The fix routes internal navigation through the locale-aware
 * `Link` from `@/i18n/routing` (next-intl `createNavigation`), matching the
 * convention `ListingCard` / `ListingDetailContent` already use.
 *
 * This test renders a received inquiry and pins the locale-prefixed href; it
 * fails against the old `next/link` implementation (the global `next/link`
 * mock in src/test/setup.tsx renders a bare `<a href>` with no prefix).
 */
/// <reference types="vitest/globals" />

import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

// Simulate next-intl's locale-aware Link (createNavigation). With
// localePrefix 'as-needed' and a non-default active locale, the Link prefixes
// the active locale onto the href — exactly the segment a raw next/link drops.
// We hard-code 'de' (a non-default locale) so the regression is observable: the
// raw next/link mock renders href="/listings/l-1", whereas the locale-aware
// Link renders "/de/listings/l-1".
vi.mock('@/i18n/routing', () => ({
  Link: ({
    children,
    href,
    ...rest
  }: {
    children: React.ReactNode;
    href: string;
    className?: string;
  }) => (
    <a href={href === '/' ? '/de' : `/de${href}`} {...rest}>
      {children}
    </a>
  ),
  usePathname: () => '/de',
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}));

const useReceivedInquiries = vi.fn();
vi.mock('@ppt/reality-api-client', () => ({
  useReceivedInquiries: (...args: unknown[]) => useReceivedInquiries(...args),
}));

vi.mock('@/components/auth', () => ({
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));

import AgencyInquiriesPage from './page';

function makeInquiry(overrides: Record<string, unknown> = {}) {
  return {
    id: 'inq-1',
    listingId: 'l-1',
    listingTitle: 'Beautiful Apartment',
    name: 'Jane Buyer',
    email: 'jane@example.com',
    phone: '+421 900 000 000',
    message: 'Is this still available?',
    status: 'pending',
    createdAt: '2026-01-01T00:00:00Z',
    ...overrides,
  };
}

describe('AgencyInquiriesPage — locale-aware listing links', () => {
  it('prefixes the active locale onto internal listing links', () => {
    useReceivedInquiries.mockReturnValue({
      data: { data: [makeInquiry()], totalPages: 1 },
      isLoading: false,
      error: null,
    });

    render(<AgencyInquiriesPage />);

    // The listing link must carry the active `/de` locale prefix. Against the
    // old `next/link` implementation this is `/listings/l-1` and the assertion
    // fails.
    const link = screen.getByRole('link', { name: 'Beautiful Apartment' });
    expect(link).toHaveAttribute('href', '/de/listings/l-1');
  });
});

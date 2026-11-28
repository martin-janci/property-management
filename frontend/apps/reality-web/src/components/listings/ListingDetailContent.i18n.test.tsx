/**
 * ListingDetailContent i18n tests
 *
 * Locks in that the listing-detail breadcrumb landmark exposes a *localized*
 * accessible name (`listing.breadcrumb`) in every configured locale, instead
 * of the hardcoded English `aria-label="Breadcrumb"` it used to ship with.
 *
 * Before the fix the breadcrumb `<nav>` was labelled with a literal
 * "Breadcrumb" string, so screen-reader users on sk/cs/de/pl/hu got an English
 * landmark name. These assertions fail if that literal ever comes back (the
 * non-English locales would no longer match their catalog value).
 */

import type { ListingDetail } from '@ppt/reality-api-client';
import { render, screen } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import csMessages from '../../../messages/cs.json';
import deMessages from '../../../messages/de.json';
import enMessages from '../../../messages/en.json';
import huMessages from '../../../messages/hu.json';
import plMessages from '../../../messages/pl.json';
import skMessages from '../../../messages/sk.json';

// Mutable locale/messages holder shared with the hoisted next-intl mock below.
const intl = vi.hoisted(() => ({
  locale: 'en' as string,
  messages: {} as Record<string, Record<string, Record<string, string>>>,
}));

// Override the global next-intl mock (src/test/setup.tsx echoes the key) with
// one that returns the *real* localized strings, so a hardcoded English label
// leaking back into the component is observable per-locale.
vi.mock('next-intl', () => ({
  useTranslations: (namespace?: string) => (key: string) => {
    const ns = namespace ? intl.messages[intl.locale]?.[namespace] : undefined;
    return ns?.[key] ?? key;
  },
  useLocale: () => intl.locale,
  useMessages: () => intl.messages[intl.locale] ?? {},
  NextIntlClientProvider: ({ children }: { children: React.ReactNode }) => children,
}));

vi.mock('./useListingPreviewLayout', () => ({
  useListingPreviewLayout: () => ({
    previewLayout: null,
    inPreview: false,
    sendSectionClick: vi.fn(),
  }),
}));

vi.mock('@ppt/reality-api-client', () => ({
  useCreateInquiry: () => ({ mutateAsync: vi.fn(), isPending: false, isError: false }),
}));

vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));

vi.mock('@/i18n/routing', () => ({
  Link: ({ children, href }: { children: React.ReactNode; href: string }) => (
    <a href={href}>{children}</a>
  ),
  usePathname: () => '/',
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}));

import { ListingDetailContent } from './ListingDetailContent';

const LOCALES = ['en', 'sk', 'cs', 'de', 'pl', 'hu'] as const;

beforeAll(() => {
  intl.messages = {
    en: enMessages as never,
    sk: skMessages as never,
    cs: csMessages as never,
    de: deMessages as never,
    pl: plMessages as never,
    hu: huMessages as never,
  };
});

afterEach(() => {
  intl.locale = 'en';
});

const listing: ListingDetail = {
  id: 'listing-1',
  slug: 'beautiful-apartment',
  title: 'Beautiful Apartment',
  propertyType: 'apartment',
  transactionType: 'sale',
  status: 'active',
  price: 150000,
  currency: 'EUR',
  area: 75,
  rooms: 3,
  address: {
    street: 'Main St 1',
    city: 'Bratislava',
    district: 'Old Town',
    postalCode: '81101',
    country: 'SK',
  },
  isFeatured: false,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
  description: 'A lovely place to live.',
  features: {},
  photos: [],
  agent: { id: 'a1', name: 'Agent', email: 'a@example.com' },
  viewCount: 0,
  favoriteCount: 0,
};

describe('ListingDetailContent breadcrumb i18n', () => {
  it('ships a listing.breadcrumb label in every configured locale', () => {
    for (const locale of LOCALES) {
      const label = intl.messages[locale]?.listing?.breadcrumb;
      expect(label, `missing listing.breadcrumb in messages/${locale}.json`).toBeTruthy();
    }
  });

  for (const locale of LOCALES) {
    it(`labels the breadcrumb landmark with the ${locale} catalog value`, () => {
      intl.locale = locale;
      const expected = intl.messages[locale].listing.breadcrumb;

      render(<ListingDetailContent listing={listing} />);

      // The breadcrumb <nav> must be reachable by its localized accessible name.
      expect(screen.getByRole('navigation', { name: expected })).toBeInTheDocument();
    });
  }

  it('does not hardcode the English "Breadcrumb" label in non-English locales', () => {
    // Regression guard: the component previously shipped aria-label="Breadcrumb"
    // literally. For a non-English locale the landmark name must be the
    // translated value, not that English literal.
    intl.locale = 'sk';
    const skLabel = intl.messages.sk.listing.breadcrumb;
    expect(skLabel).not.toBe('Breadcrumb');

    render(<ListingDetailContent listing={listing} />);

    expect(screen.getByRole('navigation', { name: skLabel })).toBeInTheDocument();
    expect(screen.queryByRole('navigation', { name: 'Breadcrumb' })).not.toBeInTheDocument();
  });
});

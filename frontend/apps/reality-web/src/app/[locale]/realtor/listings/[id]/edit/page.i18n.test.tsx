/**
 * Regression guard for the realtor listing-edit i18n surface
 * (code-review-reality-web-listing-edit-pages-no-i18n).
 *
 * The sibling account wizard (`account/listings/[id]/edit`) already pins its
 * i18n via `page.i18n.test.tsx`, but the *realtor* listing-edit page — the
 * other half of the plural "listing edit pages" finding — had no such guard.
 * It renders its own chrome through `useTranslations('pages.realtorListingEdit')`
 * and delegates the whole form to `<ListingForm>` (`useTranslations('listingForm')`).
 *
 * These tests pin that every rendered label on the edit page flows through a
 * next-intl translation key instead of a hardcoded literal: under the global
 * next-intl mock (src/test/setup.tsx) `t(key)` returns the key, so a localized
 * label renders as its key and no raw Slovak/English literal survives. This
 * stops the resolved state from silently regressing back to hardcoded copy
 * (which would leave cs/de/en/hu/pl visitors seeing Slovak).
 */

import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import EditListingPage from './page';

// Provide the dynamic `[id]` route param the page needs to load (the global
// setup mock only supplies `locale`).
vi.mock('next/navigation', () => ({
  useParams: () => ({ locale: 'en', id: '42' }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn(), back: vi.fn() }),
  usePathname: () => '/en/realtor/listings/42/edit',
  useSearchParams: () => new URLSearchParams(),
}));

// Header/Footer + ProtectedRoute pull in the auth context, irrelevant here.
vi.mock('@/components/ui', () => ({ Header: () => null, Footer: () => null }));
vi.mock('@/components/auth', () => ({
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

// Resolve the listing fetch so the page renders the form; keep the real
// RealtorApiError (the error hook uses `instanceof`), stub only the network calls.
vi.mock('@/lib/realtor-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/realtor-api')>();
  return {
    ...actual,
    getMyListing: vi.fn().mockResolvedValue({
      id: '42',
      status: 'active',
      title: 'Pekný byt',
      description: 'Popis inzerátu',
      transactionType: 'sale',
      propertyType: 'apartment',
      street: 'Pribinova 25',
      city: 'Bratislava',
      postalCode: '81109',
      price: 245000,
      currency: 'EUR',
      sizeSqm: 72,
      rooms: 3,
    }),
    updateListing: vi.fn(),
  };
});

describe('realtor listing-edit page i18n', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders the heading, subtitle and back control through translation keys', async () => {
    render(<EditListingPage />);
    // `pages.realtorListingEdit.*` → under the mock each renders as its key.
    expect(await screen.findByRole('heading', { name: 'title' })).toBeInTheDocument();
    expect(screen.getByText('subtitle')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'back' })).toBeInTheDocument();
  });

  it('drives the delegated ListingForm labels through the listingForm namespace', async () => {
    render(<EditListingPage />);
    await screen.findByRole('heading', { name: 'title' });
    // A representative slice of `listingForm.*` field labels + option labels.
    for (const key of [
      'labelTitle',
      'labelDescription',
      'labelPropertyType',
      'labelTransaction',
      'labelPrice',
      'labelCity',
      'labelStreet',
      'propertyTypeApartment',
      'transactionSale',
    ]) {
      expect(screen.getByText(key)).toBeInTheDocument();
    }
    // The submit label is supplied by the page (`t('submit')`), not the form.
    expect(screen.getByRole('button', { name: 'submit' })).toBeInTheDocument();
  });

  it('does not render any hardcoded Slovak user-facing strings', async () => {
    render(<EditListingPage />);
    await screen.findByRole('heading', { name: 'title' });
    // These were the Slovak catalog values — none may appear as a raw literal
    // when the mock makes every translated string render as its key.
    for (const slovak of [
      'Upraviť inzerát', // pages.realtorListingEdit.title
      'Aktualizujte údaje svojho inzerátu.', // .subtitle
      '← Späť na inzeráty', // .back
      'Uložiť zmeny', // .submit
      'Typ nehnuteľnosti', // listingForm.labelPropertyType
      'Na predaj', // listingForm.transactionSale
      'Byt', // listingForm.propertyTypeApartment
    ]) {
      expect(screen.queryByText(slovak)).toBeNull();
    }
  });
});

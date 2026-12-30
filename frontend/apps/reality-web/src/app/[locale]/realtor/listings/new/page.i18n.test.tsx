/**
 * Regression guard for the realtor create-listing page i18n surface
 * (code-review-reality-web-realtor-routes-unlocalized).
 *
 * The broad "realtor route group is unlocalized" finding was already resolved
 * on dev: this page renders its chrome through
 * `useTranslations('pages.realtorListingCreate')` and delegates the form to
 * `<ListingForm>` (`useTranslations('listingForm')`). Unlike the sibling
 * listing-edit page, the create page had no dedicated i18n test pinning it.
 * This guard closes that gap so the resolved state cannot silently regress
 * back to hardcoded copy (which would leave cs/de/en/hu/pl visitors seeing
 * Slovak, or sk visitors seeing English).
 *
 * Under the global next-intl mock (src/test/setup.tsx) `t(key)` returns the
 * key, so a localized label renders as its key and no raw literal survives.
 */

import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import CreateListingPage from './page';

// Header/Footer + ProtectedRoute pull in the auth context, irrelevant here.
vi.mock('@/components/ui', () => ({ Header: () => null, Footer: () => null }));
vi.mock('@/components/auth', () => ({
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

// The page delegates the submit to `createListing`; stub it, keep everything
// else (RealtorApiError) real for the error hook's `instanceof` check.
vi.mock('@/lib/realtor-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/realtor-api')>();
  return {
    ...actual,
    createListing: vi.fn(),
  };
});

describe('realtor create-listing page i18n', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders the heading, subtitle and submit label through translation keys', () => {
    render(<CreateListingPage />);
    // `pages.realtorListingCreate.*` → under the mock each renders as its key.
    expect(screen.getByRole('heading', { name: 'title' })).toBeInTheDocument();
    expect(screen.getByText('subtitle')).toBeInTheDocument();
    // The submit label is page-owned (`t('submit')`) and handed to ListingForm.
    expect(screen.getByRole('button', { name: 'submit' })).toBeInTheDocument();
  });

  it('drives a representative slice of the delegated ListingForm labels through the listingForm namespace', () => {
    render(<CreateListingPage />);
    for (const key of [
      'labelTitle',
      'labelDescription',
      'labelPropertyType',
      'labelTransaction',
      'labelPrice',
      'labelCity',
    ]) {
      expect(screen.getByText(key)).toBeInTheDocument();
    }
  });

  it('does not render any hardcoded user-facing literal copy', () => {
    render(<CreateListingPage />);
    for (const literal of [
      // English
      'Create listing',
      'Publish listing',
      'Publish a new property to Reality Portal.',
      // Slovak catalog values
      'Vytvoriť inzerát',
      'Zverejniť inzerát',
      'Zverejnite novú nehnuteľnosť na portáli Reality Portal.',
    ]) {
      expect(screen.queryByText(literal)).toBeNull();
    }
  });
});

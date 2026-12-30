/**
 * Regression guard for the realtor profile editor i18n surface
 * (code-review-reality-web-realtor-routes-unlocalized).
 *
 * The broad "realtor route group is unlocalized" finding was already resolved
 * on dev incrementally (the page renders its chrome through
 * `useTranslations('pages.realtorProfile')` and its error copy through
 * `useRealtorErrorMessage()` → `realtor.*`), but — unlike the analytics and
 * listing-edit pages — the profile editor had no dedicated i18n test pinning
 * it. This guard closes that gap so the resolved state cannot silently
 * regress back to the hardcoded English the finding called out
 * ('Loading profile…', 'Name is required', 'Could not load profile.',
 * 'Could not save profile.').
 *
 * Under the global next-intl mock (src/test/setup.tsx) `t(key)` returns the
 * key, so a localized label renders as its key and no raw English/Slovak
 * literal survives.
 */

import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import ProfilePage from './page';

// Header/Footer + ProtectedRoute pull in the auth context, irrelevant here.
vi.mock('@/components/ui', () => ({ Header: () => null, Footer: () => null }));
vi.mock('@/components/auth', () => ({
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

// Resolve the profile fetch so the editor form renders; keep the real
// RealtorApiError (the error hook uses `instanceof`), stub only the network calls.
vi.mock('@/lib/realtor-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/realtor-api')>();
  return {
    ...actual,
    getMyRealtorProfile: vi.fn().mockResolvedValue({
      id: '1',
      email: 'maklér@example.sk',
      name: 'Jozef Novák',
      phone: '+421 900 000 000',
      title: 'Senior maklér',
      bio: 'Popis',
      licenseNumber: 'SK-123',
      specializations: ['Byty', 'Komerčné'],
    }),
    updateMyRealtorProfile: vi.fn(),
  };
});

describe('realtor profile page i18n', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders the heading, subtitle and every field label through translation keys', async () => {
    render(<ProfilePage />);
    // `pages.realtorProfile.*` → under the mock each renders as its key.
    expect(await screen.findByRole('heading', { name: 'title' })).toBeInTheDocument();
    expect(screen.getByText('subtitle')).toBeInTheDocument();
    for (const key of [
      'labelName',
      'labelEmail',
      'emailHint',
      'labelPhone',
      'labelTitle',
      'labelBio',
      'labelLicense',
      'labelSpecializations',
      'specializationsHint',
    ]) {
      expect(screen.getByText(key)).toBeInTheDocument();
    }
    // The submit label is page-owned (`t('save')`).
    expect(screen.getByRole('button', { name: 'save' })).toBeInTheDocument();
  });

  it('does not render any hardcoded user-facing literal copy', async () => {
    render(<ProfilePage />);
    await screen.findByRole('heading', { name: 'title' });
    // The English literals the finding called out, plus the Slovak catalog
    // values — none may appear as a raw literal when the mock makes every
    // translated string render as its key.
    for (const literal of [
      // English (finding examples)
      'Loading profile…',
      'Name is required',
      'Could not load profile.',
      'Could not save profile.',
      'Realtor profile',
      'Save changes',
      // Slovak catalog values
      'Načítava sa profil…',
      'Meno je povinné',
      'Profil sa nepodarilo načítať.',
      'Profil sa nepodarilo uložiť.',
      'Profil makléra',
      'Uložiť zmeny',
    ]) {
      expect(screen.queryByText(literal)).toBeNull();
    }
  });
});

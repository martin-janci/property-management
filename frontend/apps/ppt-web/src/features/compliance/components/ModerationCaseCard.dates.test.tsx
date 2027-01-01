/// <reference types="vitest/globals" />
/**
 * ModerationCaseCard date-localization regression test.
 *
 * History: the card formatted the "Created" date through a hardcoded
 * `toLocaleDateString('en-GB', …)` helper, so the footer rendered English month
 * abbreviations ("Oct") inside an otherwise fully-translated card for Slovak/
 * Czech/German/Polish/Hungarian moderators. The helper now formats off the
 * active i18n language via `getActiveLocale()` (the app's documented locale
 * convention in `lib/locale`).
 *
 * These tests render the card under a non-English locale (German) and assert
 * the month segment is the localized abbreviation ("Okt.") rather than the
 * English one ("Oct"). They fail while the helper hardcodes `en-GB` and pass
 * once it reads the active locale. Mirrors the sibling
 * `DsaTransparencyReportCard.dates.test.tsx` (#3791).
 */
import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import { afterEach, describe, expect, it } from 'vitest';
import { type ModerationCase, ModerationCaseCard } from './ModerationCaseCard';

// October's short form differs between en-GB ("Oct") and German ("Okt."),
// making it a clean discriminator for the active formatting locale.
const case_: ModerationCase = {
  id: 'mod-case-1',
  content_type: 'listing',
  content_id: 'c-1',
  content_owner: { user_id: 'u-1', name: 'Owner' },
  status: 'pending',
  priority: 1,
  appeal_filed: false,
  created_at: '2024-10-15',
  age_hours: 5,
};

afterEach(async () => {
  // Restore the default test language so locale state can't leak into other
  // tests sharing the global i18n instance (see src/test/setup.ts).
  await i18n.changeLanguage('en');
});

describe('ModerationCaseCard date localization', () => {
  it('formats the created date using the active locale', async () => {
    await i18n.changeLanguage('de');
    render(<ModerationCaseCard case_={case_} showActions={false} />);

    const created = screen.getByText((content) => content.includes('Okt'));
    expect(created).toBeInTheDocument();
    expect(created.textContent ?? '').not.toContain('Oct');
  });

  it('still formats dates in English month abbreviations under en', async () => {
    await i18n.changeLanguage('en');
    render(<ModerationCaseCard case_={case_} showActions={false} />);

    expect(screen.getByText((content) => content.includes('Oct'))).toBeInTheDocument();
  });
});

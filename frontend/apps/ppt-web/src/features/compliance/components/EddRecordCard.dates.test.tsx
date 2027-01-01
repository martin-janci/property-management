/// <reference types="vitest/globals" />
/**
 * EddRecordCard date-localization regression test.
 *
 * History: the card formatted every date through a hardcoded
 * `toLocaleDateString('en-GB', …)` helper, so the "Initiated"/"Next review"/
 * "Expires"/"Completed" lines rendered English month abbreviations ("Oct")
 * inside an otherwise fully-translated card for Slovak/Czech/German/Polish/
 * Hungarian managers. The helper now formats off the active i18n language via
 * `getActiveLocale()` (the app's documented locale convention in `lib/locale`).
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
import { type EddRecord, EddRecordCard } from './EddRecordCard';

// October's short form differs between en-GB ("Oct") and German ("Okt."),
// making it a clean discriminator for the active formatting locale.
const record: EddRecord = {
  id: 'edd-1',
  aml_assessment_id: 'a-1',
  party_id: 'p-1',
  status: 'in_progress',
  documents_requested: [],
  documents_received: [],
  compliance_notes: [],
  initiated_at: '2024-10-15',
  initiated_by: 'u-1',
};

afterEach(async () => {
  // Restore the default test language so locale state can't leak into other
  // tests sharing the global i18n instance (see src/test/setup.ts).
  await i18n.changeLanguage('en');
});

describe('EddRecordCard date localization', () => {
  it('formats the initiated date using the active locale', async () => {
    await i18n.changeLanguage('de');
    render(<EddRecordCard record={record} showActions={false} />);

    const initiated = screen.getByText((content) => content.includes('Okt'));
    expect(initiated).toBeInTheDocument();
    expect(initiated.textContent ?? '').not.toContain('Oct');
  });

  it('still formats dates in English month abbreviations under en', async () => {
    await i18n.changeLanguage('en');
    render(<EddRecordCard record={record} showActions={false} />);

    expect(screen.getByText((content) => content.includes('Oct'))).toBeInTheDocument();
  });
});

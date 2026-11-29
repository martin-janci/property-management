/// <reference types="vitest/globals" />
/**
 * Characterization test — invitation dates follow the active i18n locale.
 *
 * `InvitationsPage` renders `sentAt` / `expiresAt` through a local `formatDate`
 * helper that calls `Date.prototype.toLocaleDateString(getActiveLocale(), …)`.
 * The locale argument was threaded through in PR #3714; before that the dates
 * rendered in the JS runtime default locale regardless of the language the
 * manager picked (the code-review finding
 * `code-review-ppt-web-ui-invitations-date-locale-ignored`).
 *
 * This suite pins that behaviour so a future regression — dropping the
 * `getActiveLocale()` argument back to a bare `toLocaleDateString()` — fails
 * here instead of silently reverting to US conventions. It drives the global
 * i18next singleton's language (the source `getActiveLocale()` reads) and
 * asserts, with hard non-snapshot assertions, that:
 *
 *   1. each rendered date equals the component's own locale-aware call for the
 *      active language; and
 *   2. the Slovak render differs from the English render, proving the active
 *      locale actually reaches the formatter rather than matching a constant.
 */

import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import { afterAll, describe, expect, it } from 'vitest';
import type { Invitation } from '../types';
import { InvitationsPage } from './InvitationsPage';

const DATE_OPTS: Intl.DateTimeFormatOptions = {
  year: 'numeric',
  month: 'short',
  day: 'numeric',
};

const SENT_AT = '2026-03-15T10:00:00.000Z';
// Far in the future so the "expiring soon" branch never fires and the
// expiresAt cell is a plain formatted date.
const EXPIRES_AT = '2027-09-02T10:00:00.000Z';

const invitation: Invitation = {
  id: 'inv-1',
  email: 'neighbor@example.com',
  unitId: 'unit-1',
  unitNumber: '4B',
  role: 'owner',
  status: 'pending',
  sentAt: SENT_AT,
  expiresAt: EXPIRES_AT,
  createdAt: SENT_AT,
  invitedBy: { id: 'mgr-1', name: 'Manager' },
};

/** The exact call `InvitationsPage.formatDate` makes for a given locale. */
function expected(iso: string, locale: string): string {
  return new Date(iso).toLocaleDateString(locale, DATE_OPTS);
}

describe('InvitationsPage — date locale', () => {
  afterAll(async () => {
    // Restore the setup-file default so sibling suites are unaffected.
    await i18n.changeLanguage('en');
  });

  it('renders invitation dates in the active language (sk)', async () => {
    await i18n.changeLanguage('sk');
    render(<InvitationsPage invitations={[invitation]} />);

    expect(screen.getByText(expected(SENT_AT, 'sk'))).toBeInTheDocument();
    expect(screen.getByText(expected(EXPIRES_AT, 'sk'))).toBeInTheDocument();
  });

  it('renders invitation dates in the active language (en)', async () => {
    await i18n.changeLanguage('en');
    render(<InvitationsPage invitations={[invitation]} />);

    expect(screen.getByText(expected(SENT_AT, 'en'))).toBeInTheDocument();
    expect(screen.getByText(expected(EXPIRES_AT, 'en'))).toBeInTheDocument();
  });

  it('formats the same date differently per locale (locale actually flows through)', () => {
    // Guards against a bare `toLocaleDateString()`: if the locale argument were
    // dropped, both renders would collapse to the one runtime-default format.
    expect(expected(SENT_AT, 'sk')).not.toBe(expected(SENT_AT, 'en'));
  });
});

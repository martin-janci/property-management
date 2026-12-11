/**
 * MoreMenu unit tests.
 *
 * MoreMenu was extracted verbatim from App.tsx (churn-hotspot refactor) and
 * fully localized in #4021. These tests lock the contract the app shell relies
 * on: every row and the header go through i18n (no hardcoded English literal),
 * and tapping a row calls `onNavigate` with the row's `screen`. The global
 * react-i18next mock (src/test/setup.ts) returns the key verbatim, so each
 * localized string renders as its KEY — a surviving English literal would mean
 * a row (or the header) bypassed `t()`.
 */

import { fireEvent, render, screen } from '@testing-library/react-native';
import { MoreMenu } from './MoreMenu';

// Every MORE_ITEMS row, keyed by the i18n key it must resolve through, mapped
// to the `screen` it navigates to. Mirrors the MORE_ITEMS array in MoreMenu.tsx.
const ROWS: ReadonlyArray<{ labelKey: string; screen: string }> = [
  { labelKey: 'notifications.title', screen: 'Notifications' },
  { labelKey: 'messages.title', screen: 'Messages' },
  { labelKey: 'neighbors.title', screen: 'Neighbors' },
  { labelKey: 'meters.title', screen: 'Meters' },
  { labelKey: 'personMonths.title', screen: 'PersonMonths' },
  { labelKey: 'scanner.title', screen: 'Scanner' },
  { labelKey: 'outages.title', screen: 'Outages' },
  { labelKey: 'news.title', screen: 'News' },
  { labelKey: 'forms.title', screen: 'Forms' },
  { labelKey: 'buildings.title', screen: 'Buildings' },
  { labelKey: 'leases.title', screen: 'Leases' },
  { labelKey: 'profile.title', screen: 'Profile' },
];

// English literals that must NOT survive once every string is routed through
// t() (the mock renders keys, so any of these on screen means a missed t()).
const FORBIDDEN_LITERALS = [
  'More',
  'Everything else available in the app.',
  'Notifications',
  'Messages',
  'Neighbours',
  'Meters',
  'Person-months',
  'Outages',
  'News',
  'Forms',
  'Buildings',
  'Leases',
  'Profile',
];

describe('MoreMenu', () => {
  it('routes the header title and subtitle through i18n', async () => {
    await render(<MoreMenu onNavigate={jest.fn()} />);
    expect(screen.getByText('more.title')).toBeOnTheScreen();
    expect(screen.getByText('more.subtitle')).toBeOnTheScreen();
  });

  it.each(ROWS)('routes the $screen row through i18n ($labelKey)', async ({ labelKey }) => {
    await render(<MoreMenu onNavigate={jest.fn()} />);
    // t(key) => key under the global mock: a localized row renders its KEY.
    expect(screen.getByText(labelKey)).toBeOnTheScreen();
  });

  it('renders no hardcoded English literal (every string goes through t())', async () => {
    await render(<MoreMenu onNavigate={jest.fn()} />);
    for (const literal of FORBIDDEN_LITERALS) {
      expect(screen.queryByText(literal)).toBeNull();
    }
  });

  it.each(ROWS)(
    'calls onNavigate with "$screen" when the $screen row is pressed',
    async ({ labelKey, screen: target }) => {
      const onNavigate = jest.fn();
      await render(<MoreMenu onNavigate={onNavigate} />);
      await fireEvent.press(screen.getByText(labelKey));
      expect(onNavigate).toHaveBeenCalledWith(target);
    }
  );
});

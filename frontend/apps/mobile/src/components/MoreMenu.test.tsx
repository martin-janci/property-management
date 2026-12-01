/**
 * MoreMenu unit tests.
 *
 * MoreMenu was extracted verbatim from App.tsx (churn-hotspot refactor). These
 * tests lock the contract the app shell relies on: rows render, `labelKey` rows
 * go through i18n (not a hardcoded literal), and tapping a row calls
 * `onNavigate` with the row's `screen`. The global react-i18next mock
 * (src/test/setup.ts) returns the key verbatim, so a `labelKey` row renders the
 * KEY and a plain-`label` row renders the English literal.
 */

import { fireEvent, render, screen } from '@testing-library/react-native';
import { MoreMenu } from './MoreMenu';

describe('MoreMenu', () => {
  it('renders a plain-label row as its literal', async () => {
    await render(<MoreMenu onNavigate={jest.fn()} />);
    expect(screen.getByText('Notifications')).toBeOnTheScreen();
  });

  it('routes a labelKey row through i18n (renders the key, not a literal)', async () => {
    await render(<MoreMenu onNavigate={jest.fn()} />);
    // t(key) => key under the global mock.
    expect(screen.getByText('personMonths.title')).toBeOnTheScreen();
    expect(screen.getByText('scanner.title')).toBeOnTheScreen();
    expect(screen.queryByText('Person-months')).toBeNull();
  });

  it('calls onNavigate with the row screen when a row is pressed', async () => {
    const onNavigate = jest.fn();
    await render(<MoreMenu onNavigate={onNavigate} />);
    await fireEvent.press(screen.getByText('Messages'));
    expect(onNavigate).toHaveBeenCalledWith('Messages');
  });
});

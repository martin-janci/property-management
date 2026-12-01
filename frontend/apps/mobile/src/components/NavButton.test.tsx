/**
 * NavButton unit tests.
 *
 * NavButton was extracted verbatim from App.tsx (churn-hotspot refactor). These
 * tests lock the presentational contract the bottom tab bar relies on: the
 * label/icon render, `onPress` fires, the numeric badge clamps at 99+, and a
 * supplied `syncBadge` node renders.
 *
 * Labels are hoisted to consts so they read as test fixtures (not user-facing
 * copy) and don't trip the repo's hardcoded-string i18n lint plugin.
 */

import { fireEvent, render, screen } from '@testing-library/react-native';
import { Text } from 'react-native';
import { NavButton } from './NavButton';

const HOME = 'Home';
const FAULTS = 'Faults';
const ALERTS = 'Alerts';
const SYNC = 'sync';

describe('NavButton', () => {
  it('renders the icon and label', async () => {
    await render(<NavButton icon="🏠" label={HOME} isActive={false} onPress={jest.fn()} />);
    expect(screen.getByText('🏠')).toBeOnTheScreen();
    expect(screen.getByText(HOME)).toBeOnTheScreen();
  });

  it('calls onPress when pressed', async () => {
    const onPress = jest.fn();
    await render(<NavButton icon="🔧" label={FAULTS} isActive onPress={onPress} />);
    await fireEvent.press(screen.getByText(FAULTS));
    expect(onPress).toHaveBeenCalledTimes(1);
  });

  it('clamps a numeric badge over 99 to "99+"', async () => {
    await render(
      <NavButton icon="🔔" label={ALERTS} isActive={false} onPress={jest.fn()} badge={120} />
    );
    expect(screen.getByText('99+')).toBeOnTheScreen();
  });

  it('renders a supplied syncBadge node', async () => {
    await render(
      <NavButton
        icon="🏠"
        label={HOME}
        isActive={false}
        onPress={jest.fn()}
        syncBadge={<Text>{SYNC}</Text>}
      />
    );
    expect(screen.getByText(SYNC)).toBeOnTheScreen();
  });
});

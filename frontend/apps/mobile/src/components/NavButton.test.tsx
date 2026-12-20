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

  it('suppresses the badge for a zero count without rendering a bare "0"', async () => {
    // Regression: `badge && badge > 0` short-circuits on badge={0} to the
    // numeric 0, which React Native renders as a bare text node inside a
    // <View> → "Text strings must be rendered within a <Text> component".
    await render(
      <NavButton icon="🔔" label={ALERTS} isActive={false} onPress={jest.fn()} badge={0} />
    );
    expect(screen.queryByText('0')).toBeNull();
    expect(JSON.stringify(screen.toJSON())).not.toContain('>0<');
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

  it('exposes a button role whose accessible name is the tab label', async () => {
    // The tab is icon-first; without an explicit role + label, assistive tech
    // would announce it as an unlabelled container. Match the repo convention
    // (Pressable + accessibilityRole="button") used by the sibling components.
    await render(<NavButton icon="🔧" label={FAULTS} isActive={false} onPress={jest.fn()} />);
    expect(screen.getByRole('button', { name: FAULTS })).toBeOnTheScreen();
  });

  it('marks the active tab as selected for assistive tech', async () => {
    await render(<NavButton icon="🏠" label={HOME} isActive onPress={jest.fn()} />);
    expect(screen.getByRole('button', { name: HOME }).props.accessibilityState?.selected).toBe(
      true
    );
  });

  it('marks an inactive tab as not selected', async () => {
    await render(<NavButton icon="🔔" label={ALERTS} isActive={false} onPress={jest.fn()} />);
    expect(screen.getByRole('button', { name: ALERTS }).props.accessibilityState?.selected).toBe(
      false
    );
  });
});

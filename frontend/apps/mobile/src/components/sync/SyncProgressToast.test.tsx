/**
 * SyncProgressToast — unit tests
 * (code-review-mobile-rn-sync-components-zero-tests).
 *
 * The floating sync-progress toast was untested (the App shell suite mocks all
 * of `./components/sync` to `() => null`). These tests lock its visibility
 * gate, the in-progress vs complete vs failed icon/message branches, the retry
 * affordance that only appears on failure, the dismiss button, and the 3s
 * auto-dismiss that fires only on a clean (failure-free) completion.
 *
 * react-i18next is mocked in src/test/setup.ts so `t` returns the key.
 */

import { act, fireEvent, render, screen } from '@testing-library/react-native';
import { SyncProgressToast } from './SyncProgressToast';

const baseProps = {
  visible: true,
  progress: 50,
  total: 10,
  current: 5,
  failed: 0,
  isComplete: false,
  onDismiss: jest.fn(),
};

describe('SyncProgressToast', () => {
  it('renders nothing when not visible', async () => {
    await render(<SyncProgressToast {...baseProps} visible={false} onDismiss={jest.fn()} />);
    expect(screen.toJSON()).toBeNull();
  });

  it('shows in-progress icon and progress message while syncing', async () => {
    await render(<SyncProgressToast {...baseProps} onDismiss={jest.fn()} />);
    expect(screen.getByText('↻')).toBeTruthy();
    expect(screen.getByText('sync.syncProgress')).toBeTruthy();
  });

  it('shows the complete icon and message on a clean completion', async () => {
    await render(<SyncProgressToast {...baseProps} isComplete onDismiss={jest.fn()} />);
    expect(screen.getByText('✓')).toBeTruthy();
    expect(screen.getByText('sync.syncComplete')).toBeTruthy();
  });

  it('shows the failed icon, message and retry button on a failed completion', async () => {
    const onRetry = jest.fn();
    await render(
      <SyncProgressToast
        {...baseProps}
        isComplete
        failed={2}
        onDismiss={jest.fn()}
        onRetry={onRetry}
      />
    );
    expect(screen.getByText('⚠')).toBeTruthy();
    expect(screen.getByText('sync.syncFailed')).toBeTruthy();
    fireEvent.press(screen.getByText('sync.retry'));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it('does not render retry while sync is still in progress', async () => {
    await render(<SyncProgressToast {...baseProps} onRetry={jest.fn()} onDismiss={jest.fn()} />);
    expect(screen.queryByText('sync.retry')).toBeNull();
  });

  it('calls onDismiss when the dismiss button is pressed', async () => {
    const onDismiss = jest.fn();
    await render(<SyncProgressToast {...baseProps} onDismiss={onDismiss} />);
    fireEvent.press(screen.getByText('✕'));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('auto-dismisses after 3s on a clean completion', async () => {
    jest.useFakeTimers();
    try {
      const onDismiss = jest.fn();
      await render(
        <SyncProgressToast {...baseProps} isComplete failed={0} onDismiss={onDismiss} />
      );
      expect(onDismiss).not.toHaveBeenCalled();
      act(() => {
        jest.advanceTimersByTime(3000);
      });
      expect(onDismiss).toHaveBeenCalledTimes(1);
    } finally {
      jest.useRealTimers();
    }
  });

  it('does not auto-dismiss when the completion had failures', async () => {
    jest.useFakeTimers();
    try {
      const onDismiss = jest.fn();
      await render(
        <SyncProgressToast {...baseProps} isComplete failed={1} onDismiss={onDismiss} />
      );
      act(() => {
        jest.advanceTimersByTime(5000);
      });
      expect(onDismiss).not.toHaveBeenCalled();
    } finally {
      jest.useRealTimers();
    }
  });
});

/**
 * PendingSyncIndicator — unit tests
 * (code-review-mobile-rn-sync-components-zero-tests).
 *
 * Inline "will sync when online" indicator, previously untested (the App shell
 * suite mocks all of `./components/sync` to `() => null`). These tests lock the
 * per-status icon + label mapping, the compact (icon-only) mode, the
 * "saved locally" sub-line for pending items with a timestamp, and the retry
 * affordance that only appears for failed items.
 *
 * The global setup (src/test/setup.ts) mocks react-i18next so `t` returns the
 * key — hence assertions on the `sync.*` keys.
 */

import { fireEvent, render, screen } from '@testing-library/react-native';
import { PendingSyncIndicator } from './PendingSyncIndicator';

describe('PendingSyncIndicator', () => {
  it('renders the pending status icon and label', async () => {
    await render(<PendingSyncIndicator status="pending" />);
    expect(screen.getByText('⏳')).toBeTruthy();
    expect(screen.getByText('sync.willSyncWhenOnline')).toBeTruthy();
  });

  it('renders the syncing status icon and label', async () => {
    await render(<PendingSyncIndicator status="syncing" />);
    expect(screen.getByText('↻')).toBeTruthy();
    expect(screen.getByText('sync.syncing')).toBeTruthy();
  });

  it('renders the synced status icon and label', async () => {
    await render(<PendingSyncIndicator status="synced" />);
    expect(screen.getByText('✓')).toBeTruthy();
    expect(screen.getByText('sync.synced')).toBeTruthy();
  });

  it('renders the failed status icon and label', async () => {
    await render(<PendingSyncIndicator status="failed" />);
    expect(screen.getByText('⚠')).toBeTruthy();
    expect(screen.getByText('sync.failed')).toBeTruthy();
  });

  it('renders only the icon in compact mode', async () => {
    await render(<PendingSyncIndicator status="pending" compact />);
    expect(screen.getByText('⏳')).toBeTruthy();
    expect(screen.queryByText('sync.willSyncWhenOnline')).toBeNull();
  });

  it('shows the saved-locally sub-line for pending items with a timestamp', async () => {
    await render(<PendingSyncIndicator status="pending" createdAt={new Date()} />);
    expect(screen.getByText('sync.savedLocally')).toBeTruthy();
  });

  it('does not show the saved-locally sub-line for non-pending items', async () => {
    await render(<PendingSyncIndicator status="synced" createdAt={new Date()} />);
    expect(screen.queryByText('sync.savedLocally')).toBeNull();
  });

  it('shows a retry affordance only for failed items with an onRetry handler', async () => {
    const onRetry = jest.fn();
    await render(<PendingSyncIndicator status="failed" onRetry={onRetry} />);
    const retry = screen.getByText('sync.retry');
    fireEvent.press(retry);
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it('does not show retry for a failed item without an onRetry handler', async () => {
    await render(<PendingSyncIndicator status="failed" />);
    expect(screen.queryByText('sync.retry')).toBeNull();
  });
});

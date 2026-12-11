/**
 * OfflineBanner — unit tests
 * (code-review-mobile-rn-sync-components-zero-tests).
 *
 * The persistent connectivity banner was untested (the App shell suite mocks
 * all of `./components/sync` to `() => null`). These tests lock its
 * four-way message/icon selection — offline, offline-with-pending, syncing,
 * connected-with-pending — the queued-count badge, and the fully-idle case
 * where the banner renders nothing.
 *
 * react-i18next is mocked in src/test/setup.ts so `t` returns the key; the
 * `{ count }` interpolation is dropped, so we assert on the `offline.*` keys.
 */

import { render, screen } from '@testing-library/react-native';
import { OfflineBanner } from './OfflineBanner';

describe('OfflineBanner', () => {
  it('renders nothing when connected, idle and nothing is queued', async () => {
    await render(<OfflineBanner isConnected queuedActionsCount={0} />);
    expect(screen.toJSON()).toBeNull();
  });

  it('shows the offline message when disconnected with no queue', async () => {
    await render(<OfflineBanner isConnected={false} queuedActionsCount={0} />);
    expect(screen.getByText('📵')).toBeTruthy();
    expect(screen.getByText('offline.title')).toBeTruthy();
  });

  it('shows the offline-with-pending message and badge when disconnected with a queue', async () => {
    await render(<OfflineBanner isConnected={false} queuedActionsCount={4} />);
    expect(screen.getByText('📵')).toBeTruthy();
    expect(screen.getByText('offline.offlineWithPending')).toBeTruthy();
    expect(screen.getByText('4')).toBeTruthy();
  });

  it('shows the syncing message while syncing even when connected', async () => {
    await render(<OfflineBanner isConnected queuedActionsCount={2} isSyncing />);
    expect(screen.getByText('↻')).toBeTruthy();
    expect(screen.getByText('offline.syncing')).toBeTruthy();
  });

  it('shows the pending message when connected but items are still queued', async () => {
    await render(<OfflineBanner isConnected queuedActionsCount={3} />);
    expect(screen.getByText('⏳')).toBeTruthy();
    expect(screen.getByText('offline.pending')).toBeTruthy();
    expect(screen.getByText('3')).toBeTruthy();
  });
});

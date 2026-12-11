/**
 * SyncStatusBadge — unit tests
 * (code-review-mobile-rn-sync-components-zero-tests).
 *
 * The offline-sync UI shipped with zero tests; the App shell suite
 * (App.detailParams.test.tsx) jest.mock()s `./components/sync` to `() => null`,
 * so the real badge rendering was never exercised. These tests cover the
 * badge's visibility contract (hidden at zero / idle, shown while syncing),
 * the 99+ overflow cap, the syncing-vs-count rendering branch, and that the
 * size variants render without error.
 */

import { render, screen } from '@testing-library/react-native';
import { SyncStatusBadge } from './SyncStatusBadge';

describe('SyncStatusBadge', () => {
  it('renders nothing when count is zero and not syncing', async () => {
    await render(<SyncStatusBadge count={0} />);
    expect(screen.toJSON()).toBeNull();
  });

  it('renders the pending count', async () => {
    await render(<SyncStatusBadge count={5} />);
    expect(screen.getByText('5')).toBeTruthy();
  });

  it('caps the displayed count at 99+', async () => {
    await render(<SyncStatusBadge count={150} />);
    expect(screen.getByText('99+')).toBeTruthy();
    expect(screen.queryByText('150')).toBeNull();
  });

  it('shows the syncing icon instead of the count while syncing', async () => {
    await render(<SyncStatusBadge count={3} isSyncing />);
    expect(screen.getByText('↻')).toBeTruthy();
    expect(screen.queryByText('3')).toBeNull();
  });

  it('renders while syncing even when the count is zero', async () => {
    await render(<SyncStatusBadge count={0} isSyncing />);
    expect(screen.toJSON()).not.toBeNull();
    expect(screen.getByText('↻')).toBeTruthy();
  });

  it.each(['small', 'medium', 'large'] as const)(
    'renders the %s size variant without error',
    async (size) => {
      await render(<SyncStatusBadge count={7} size={size} />);
      expect(screen.getByText('7')).toBeTruthy();
    }
  );
});

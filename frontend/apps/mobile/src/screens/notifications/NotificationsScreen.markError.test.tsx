/**
 * NotificationsScreen — mark-read failure regression test
 * (code-review-mobile-rn-silent-mutate-onerror-family).
 *
 * The inbox's two write mutations used to carry `onSuccess` only, so a failed
 * POST was swallowed silently:
 *   - "Mark all as read" (`.../groups/read-all`) left the unread badge
 *     unchanged with no feedback, and
 *   - tapping an unread row (`.../groups/{id}/read`) dropped the read-receipt
 *     with nothing logged.
 * This suite locks the fix: the deliberate "Mark all as read" action now
 * surfaces an Alert on failure, and the per-row best-effort mark-read logs a
 * warning instead of failing silently (navigation still proceeds).
 *
 * The `useApiMutation` mock is a state-driven stand-in whose `mutate` invokes
 * the caller's `onSuccess` / `onError` — the exact contract the screen relies
 * on — matching the sibling `ThreadDetailScreen.send.test.tsx` approach.
 */

import type { InboxResponse } from '@ppt/api-client';
import { fireEvent, render, screen, waitFor } from '@testing-library/react-native';
import { Alert } from 'react-native';
import { NotificationsScreen } from './NotificationsScreen';

// Toggled per test to make the next `mutate` succeed or fail.
let mockMutateShouldFail = false;
const MUTATE_ERROR = 'Network unreachable';

jest.mock('../../hooks/useApi', () => ({
  useApiQuery: jest.fn(),
  useApiMutation: jest.fn(() => ({
    isPending: false,
    mutate: (vars: unknown, opts?: { onSuccess?: () => void; onError?: (e: Error) => void }) => {
      if (mockMutateShouldFail) {
        opts?.onError?.(new Error(MUTATE_ERROR));
      } else {
        opts?.onSuccess?.();
      }
    },
  })),
}));

const mockUseApiQuery = jest.requireMock('../../hooks/useApi').useApiQuery as jest.Mock;

const SAMPLE: InboxResponse = {
  totalUnread: 1,
  groups: [
    {
      group: {
        id: 'g1',
        userId: 'u1',
        groupKey: 'fault:f1',
        entityType: 'fault',
        entityId: 'f1',
        title: 'Server-sent fault update',
        notificationCount: 1,
        latestNotificationAt: '2026-11-10T08:00:00Z',
        isRead: false,
        isExpanded: false,
        createdAt: '2026-11-10T08:00:00Z',
        updatedAt: '2026-11-10T08:00:00Z',
      },
      notifications: [
        {
          id: 'n1',
          groupId: 'g1',
          userId: 'u1',
          eventType: 'fault_status_changed',
          title: 'Server-sent fault update',
          body: 'A contractor was assigned to your fault.',
          isRead: false,
          createdAt: '2026-11-10T08:00:00Z',
        },
      ],
    },
  ],
};

describe('NotificationsScreen — mark-read failure handling', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockMutateShouldFail = false;
    mockUseApiQuery.mockReturnValue({
      data: SAMPLE,
      isLoading: false,
      error: null,
      refetch: jest.fn(),
      isFetching: false,
    });
    jest.spyOn(Alert, 'alert').mockImplementation(() => undefined);
  });

  afterEach(() => {
    (Alert.alert as jest.Mock).mockRestore?.();
  });

  it('alerts the user when "Mark all as read" fails', async () => {
    mockMutateShouldFail = true;
    await render(<NotificationsScreen />);
    await fireEvent.press(screen.getByText('notifications.markAllRead'));
    await waitFor(() => expect(Alert.alert).toHaveBeenCalledTimes(1));
  });

  it('does not alert when "Mark all as read" succeeds', async () => {
    mockMutateShouldFail = false;
    await render(<NotificationsScreen />);
    await fireEvent.press(screen.getByText('notifications.markAllRead'));
    expect(Alert.alert).not.toHaveBeenCalled();
  });

  it('still navigates when a per-row mark-read fails (best-effort, no alert)', async () => {
    mockMutateShouldFail = true;
    const warn = jest.spyOn(console, 'warn').mockImplementation(() => undefined);
    const onNavigate = jest.fn();
    await render(<NotificationsScreen onNavigate={onNavigate} />);
    await fireEvent.press(screen.getByText('Server-sent fault update'));
    // Navigation proceeds despite the failed read-receipt; the failure is
    // logged, not surfaced as a blocking alert.
    expect(onNavigate).toHaveBeenCalledWith('FaultDetail', { faultId: 'f1' });
    expect(Alert.alert).not.toHaveBeenCalled();
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });
});

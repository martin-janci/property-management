/**
 * Regression: command-palette "recent commands" must not leak across users.
 *
 * Before the fix the recent list was persisted under a single GLOBAL
 * localStorage key (`ppt-command-palette-recent`), with no per-user
 * namespacing and no purge on logout. On a shared browser, user A's recent
 * commands survived into user B's session — a cross-user information leak
 * (recent commands reveal which buildings/faults/settings A had been using).
 *
 * The fix namespaces the key per authenticated user id and registers it for
 * logout purge. These tests fail on the pre-fix code (global key shared across
 * users) and pass once the key is per-user.
 */

/// <reference types="vitest/globals" />
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import type { Command } from '../types';
import {
  CommandPaletteProvider,
  useCommandPalette,
  useRegisterCommands,
} from './useCommandPalette';

// Simulated authenticated user, swapped between renders to model a
// logout → different-user-login on the same browser.
let mockUser: { id: string } | null = null;

vi.mock('../../../contexts', () => ({
  // Non-throwing optional auth accessor used by the provider; returns the
  // current simulated session.
  useOptionalAuth: () => (mockUser ? { user: mockUser } : null),
}));

const mockCommands: Command[] = [
  {
    id: 'go-buildings',
    label: 'Go to Buildings',
    description: 'View buildings',
    category: 'navigation',
    keywords: ['property', 'building'],
    icon: '🏢',
    action: vi.fn(),
  },
];

function Consumer() {
  useRegisterCommands(mockCommands);
  const { recentCommands, addToRecent } = useCommandPalette();
  return (
    <div>
      <button type="button" onClick={() => addToRecent('go-buildings')}>
        add-recent
      </button>
      <ul data-testid="recent">
        {recentCommands.map((c) => (
          <li key={c.id}>{c.label}</li>
        ))}
      </ul>
    </div>
  );
}

function wrap(children: ReactNode) {
  return <CommandPaletteProvider>{children}</CommandPaletteProvider>;
}

describe('command palette recent-commands cross-user isolation', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUser = null;
    if (typeof localStorage !== 'undefined' && localStorage.clear) {
      localStorage.clear();
    }
  });

  it('does not surface one user’s recent commands for the next user on a shared browser', async () => {
    // User A adds a recent command.
    mockUser = { id: 'user-a' };
    const first = render(wrap(<Consumer />));
    fireEvent.click(screen.getByText('add-recent'));
    await waitFor(() => {
      expect(screen.getByText('Go to Buildings')).toBeInTheDocument();
    });
    first.unmount();

    // User B logs in on the same browser (localStorage is intentionally NOT
    // cleared — that is the shared-workstation scenario).
    mockUser = { id: 'user-b' };
    render(wrap(<Consumer />));

    // User B must not see user A's recent command.
    await waitFor(() => {
      expect(screen.getByText('add-recent')).toBeInTheDocument();
    });
    expect(screen.queryByText('Go to Buildings')).not.toBeInTheDocument();
  });

  it('persists the recent list under a per-user namespaced key, not the bare global key', async () => {
    mockUser = { id: 'user-a' };
    render(wrap(<Consumer />));
    fireEvent.click(screen.getByText('add-recent'));
    await waitFor(() => {
      expect(screen.getByText('Go to Buildings')).toBeInTheDocument();
    });

    // The entry lives under the per-user key…
    expect(localStorage.getItem('ppt-command-palette-recent:user-a')).toContain('go-buildings');
    // …and NOT under the legacy shared global key.
    expect(localStorage.getItem('ppt-command-palette-recent')).toBeNull();
  });
});

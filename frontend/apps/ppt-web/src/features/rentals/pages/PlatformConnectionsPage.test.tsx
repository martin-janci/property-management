/**
 * PlatformConnectionsPage surfaces a load failure (alert + retry) instead of
 * silently rendering the "no connections" empty state when the connections
 * query fails.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { PlatformConnectionsPage } from './PlatformConnectionsPage';

function setup(overrides: Partial<Parameters<typeof PlatformConnectionsPage>[0]> = {}) {
  const props = {
    connections: [],
    units: [],
    onConnect: vi.fn(),
    onDisconnect: vi.fn().mockResolvedValue(undefined),
    onSync: vi.fn(),
    onLoadSettings: vi.fn().mockResolvedValue({}),
    onSaveSettings: vi.fn().mockResolvedValue(undefined),
    onRemoveConnection: vi.fn().mockResolvedValue(undefined),
    onCreateConnection: vi.fn(),
    onBack: vi.fn(),
    ...overrides,
  };
  render(<PlatformConnectionsPage {...props} />);
  return props;
}

describe('PlatformConnectionsPage', () => {
  it('shows an alert with retry instead of the empty state when loading fails', () => {
    const onRetry = vi.fn();
    setup({ connections: [], isError: true, onRetry });
    expect(screen.getByRole('alert')).toHaveTextContent('Failed to load platform connections');
    expect(screen.queryByText('No Platform Connections')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});

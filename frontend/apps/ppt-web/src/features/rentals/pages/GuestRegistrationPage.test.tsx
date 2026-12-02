/**
 * GuestRegistrationPage surfaces a load failure (alert + retry) instead of
 * silently rendering the "all registered" empty state when the guests query
 * fails.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { GuestRegistrationPage } from './GuestRegistrationPage';

function setup(overrides: Partial<Parameters<typeof GuestRegistrationPage>[0]> = {}) {
  const props = {
    bookingsWithPendingGuests: [],
    onRegisterGuest: vi.fn(),
    onRegisterAllGuests: vi.fn(),
    onEditGuest: vi.fn(),
    onAddGuest: vi.fn(),
    onBack: vi.fn(),
    ...overrides,
  };
  render(<GuestRegistrationPage {...props} />);
  return props;
}

describe('GuestRegistrationPage', () => {
  it('shows an alert with retry instead of the empty state when loading fails', () => {
    const onRetry = vi.fn();
    setup({ bookingsWithPendingGuests: [], isError: true, onRetry });
    expect(screen.getByRole('alert')).toHaveTextContent('Failed to load guest registrations');
    expect(screen.queryByText('All Guests Registered')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});

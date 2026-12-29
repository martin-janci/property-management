/**
 * BookingCard only offers an action when the host actually handles it.
 *
 * The card advertises a "View" control plus status-driven "Check In" /
 * "Check Out" actions, but every one of those handlers (`onView`,
 * `onCheckIn`, `onCheckOut`) is optional. The View button was rendered
 * unconditionally and the Check In / Check Out buttons were gated on the
 * booking status alone, so a host that supplies no handler (the rentals
 * dashboard passes `onCheckOut` to its "current guests" list but no
 * `onCheckIn`, and vice-versa for the upcoming list) still got a button
 * wired to an `undefined` callback — a dead control that looks clickable
 * but does nothing. The card must hide an action whose handler is absent
 * (the same pattern `onEdit` / `onCancel` already use, and the guard the
 * sibling TaxSummaryCard adopted for its optional actions) rather than
 * presenting a no-op.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { RentalBooking } from '../types';
import { BookingCard } from './BookingCard';

const baseBooking: RentalBooking = {
  id: 'b1',
  unitId: 'u1',
  unitName: 'Unit 1',
  buildingId: 'bld1',
  guestName: 'Jane Doe',
  checkIn: '2099-06-01',
  checkOut: '2099-06-05',
  status: 'confirmed',
  source: 'direct',
  guestCount: 2,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
};

describe('BookingCard', () => {
  it('hides the view action when no onView handler is provided', () => {
    render(<BookingCard booking={baseBooking} />);
    expect(screen.queryByRole('button', { name: 'View' })).not.toBeInTheDocument();
  });

  it('hides the check-in action when the status allows it but no onCheckIn handler is provided', () => {
    // Confirmed + future booking => canCheckIn is true, yet without a handler
    // the button would be a no-op, so it must not render.
    render(<BookingCard booking={baseBooking} />);
    expect(screen.queryByRole('button', { name: 'Check In' })).not.toBeInTheDocument();
  });

  it('hides the check-out action when the status allows it but no onCheckOut handler is provided', () => {
    render(<BookingCard booking={{ ...baseBooking, status: 'checked_in' }} />);
    expect(screen.queryByRole('button', { name: 'Check Out' })).not.toBeInTheDocument();
  });

  it('renders the view and check-in actions and wires their handlers when provided', () => {
    const onView = vi.fn();
    const onCheckIn = vi.fn();
    render(<BookingCard booking={baseBooking} onView={onView} onCheckIn={onCheckIn} />);

    const viewButton = screen.getByRole('button', { name: 'View' });
    const checkInButton = screen.getByRole('button', { name: 'Check In' });
    fireEvent.click(viewButton);
    fireEvent.click(checkInButton);

    expect(onView).toHaveBeenCalledWith('b1');
    expect(onCheckIn).toHaveBeenCalledWith('b1');
  });

  it('renders the check-out action and wires its handler when provided', () => {
    const onCheckOut = vi.fn();
    render(
      <BookingCard booking={{ ...baseBooking, status: 'checked_in' }} onCheckOut={onCheckOut} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Check Out' }));
    expect(onCheckOut).toHaveBeenCalledWith('b1');
  });
});

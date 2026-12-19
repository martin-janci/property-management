/// <reference types="vitest/globals" />
/**
 * PendingBookingsPage facility-name lookup swallowed-error regression
 * (code-review finding code-review-ppt-web-ui-facilities-swallowed-errors).
 *
 * `refreshBookings` resolves facility names for the pending-booking cards via a
 * secondary `listFacilities` call, run in parallel with `listPendingBookings`.
 * A failure of that secondary lookup must degrade gracefully — the pending
 * bookings still render, just without resolved names — so the call carries its
 * own `.catch` with an empty-list fallback.
 *
 * The bug: that `.catch` discarded the rejection entirely (no console.error, no
 * toast), so a failing facility lookup vanished without a trace — unlike every
 * other failure path in this page, which logs and/or toasts. The fix keeps the
 * graceful fallback but logs the error so the outage is observable.
 *
 * These tests pin both halves:
 *  - a rejected facility lookup is logged via console.error (fails on `main`,
 *    where the error is swallowed silently);
 *  - the page still renders the pending bookings despite the lookup failure
 *    (graceful degradation preserved — the whole page must not go blank).
 */
import { render, screen, waitFor } from '@testing-library/react';
import { PendingBookingsPage } from './PendingBookingsPage';

// ── api-client: facility lookup rejects; pending bookings succeed ──
const mockListFacilities = vi.fn();
const mockListPendingBookings = vi.fn();
vi.mock('@ppt/api-client', () => ({
  listFacilities: (...args: unknown[]) => mockListFacilities(...args),
  listPendingBookings: (...args: unknown[]) => mockListPendingBookings(...args),
  approveBooking: () => Promise.resolve(undefined),
  rejectBooking: () => Promise.resolve(undefined),
}));

// ── toast ──
const mockShowToast = vi.fn();
vi.mock('../../../components', () => ({
  useToast: () => ({ showToast: mockShowToast }),
}));

// ── auth: manager role ──
vi.mock('../../../contexts', () => ({
  useAuth: () => ({ user: { role: 'manager' } }),
}));

// ── router ──
vi.mock('react-router-dom', () => ({
  useNavigate: () => vi.fn(),
  useParams: () => ({ buildingId: 'b-1' }),
}));

// ── stub child components; BookingList surfaces each booking id so we can
//    assert the list still renders when the name lookup fails ──
vi.mock('../components', () => ({
  BookingList: ({ bookings }: { bookings: Array<{ id: string }> }) => (
    <div>
      {bookings.map((b) => (
        <div key={b.id} data-testid="booking-row">
          {b.id}
        </div>
      ))}
    </div>
  ),
  RejectBookingDialog: () => null,
}));

const ONE_BOOKING = {
  items: [
    {
      id: 'bk-1',
      facility_id: 'fac-1',
      start_time: '2026-09-01T10:00:00Z',
    },
  ],
  total: 1,
};

let consoleErrorSpy: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  vi.clearAllMocks();
  mockListPendingBookings.mockResolvedValue(ONE_BOOKING);
  consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
});

afterEach(() => {
  consoleErrorSpy.mockRestore();
});

describe('PendingBookingsPage facility-name lookup failure', () => {
  it('logs the error instead of swallowing it when the facility lookup rejects', async () => {
    const boom = new Error('facility lookup boom: GET /facilities 500');
    mockListFacilities.mockRejectedValueOnce(boom);

    render(<PendingBookingsPage />);

    // The failure must leave a trace — the pre-fix bare `.catch` logged nothing.
    await waitFor(() => {
      expect(consoleErrorSpy).toHaveBeenCalledWith(expect.anything(), boom);
    });
  });

  it('still renders the pending bookings when the facility lookup fails', async () => {
    mockListFacilities.mockRejectedValueOnce(new Error('transient'));

    render(<PendingBookingsPage />);

    // Graceful degradation: the booking row renders even though its name could
    // not be resolved — the lookup failure must not blank the whole page.
    expect(await screen.findByText('bk-1')).toBeInTheDocument();
    // A secondary-lookup failure is not surfaced as a page-level error toast.
    expect(mockShowToast).not.toHaveBeenCalled();
  });
});

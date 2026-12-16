/// <reference types="vitest/globals" />
/**
 * PendingBookingsPage request-ordering tests.
 *
 *  - A slow response for a previous building must not overwrite the list of
 *    the building now shown (stale-response guard).
 *  - Switching building resets pagination to page 1.
 */
import { act, render, screen, waitFor } from '@testing-library/react';
import { PendingBookingsPage } from './PendingBookingsPage';

const mockListPendingBookings = vi.fn();
vi.mock('@ppt/api-client', () => ({
  listFacilities: () => Promise.resolve({ items: [], total: 0 }),
  listPendingBookings: (...args: unknown[]) => mockListPendingBookings(...args),
  approveBooking: vi.fn(),
  rejectBooking: vi.fn(),
}));

vi.mock('../../../components', () => ({
  useToast: () => ({ showToast: vi.fn() }),
}));

vi.mock('../../../contexts', () => ({
  useAuth: () => ({ user: { role: 'manager' } }),
}));

let mockBuildingId = 'b-1';
vi.mock('react-router-dom', () => ({
  useNavigate: () => vi.fn(),
  useParams: () => ({ buildingId: mockBuildingId }),
}));

vi.mock('../components', () => ({
  BookingList: ({
    bookings,
    page,
    onPageChange,
  }: {
    bookings: Array<{ id: string; facility_name: string }>;
    page: number;
    onPageChange: (p: number) => void;
  }) => (
    <div>
      <span data-testid="page">{page}</span>
      <ul>
        {bookings.map((b) => (
          <li key={b.id}>{b.facility_name}</li>
        ))}
      </ul>
      <button type="button" onClick={() => onPageChange(page + 1)}>
        next
      </button>
    </div>
  ),
  RejectBookingDialog: () => null,
}));

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

function result(name: string) {
  return { items: [{ id: name, facility_name: name }], total: 30 };
}

describe('PendingBookingsPage request ordering', () => {
  beforeEach(() => {
    mockListPendingBookings.mockReset();
    mockBuildingId = 'b-1';
  });

  it('ignores a stale response from the previous building', async () => {
    const slow = deferred<ReturnType<typeof result>>();
    mockListPendingBookings.mockImplementation((buildingId: string) =>
      buildingId === 'b-1' ? slow.promise : Promise.resolve(result('Pool-b2'))
    );

    const { rerender } = render(<PendingBookingsPage />);
    mockBuildingId = 'b-2';
    rerender(<PendingBookingsPage />);

    expect(await screen.findByText('Pool-b2')).toBeInTheDocument();

    await act(async () => {
      slow.resolve(result('Gym-b1'));
    });
    expect(screen.queryByText('Gym-b1')).not.toBeInTheDocument();
    expect(screen.getByText('Pool-b2')).toBeInTheDocument();
  });

  it('resets to page 1 when the building changes', async () => {
    mockListPendingBookings.mockImplementation((buildingId: string) =>
      Promise.resolve(result(`list-${buildingId}`))
    );

    const { rerender } = render(<PendingBookingsPage />);
    await screen.findByText('list-b-1');
    await act(async () => {
      screen.getByRole('button', { name: 'next' }).click();
    });
    await waitFor(() => expect(screen.getByTestId('page')).toHaveTextContent('2'));

    mockBuildingId = 'b-2';
    rerender(<PendingBookingsPage />);

    await waitFor(() => expect(screen.getByTestId('page')).toHaveTextContent('1'));
    await screen.findByText('list-b-2');
    const lastCall = mockListPendingBookings.mock.calls.at(-1);
    expect(lastCall).toEqual(['b-2', { limit: 10, offset: 0 }]);
    // Page 2 of the new building is never requested.
    expect(mockListPendingBookings).not.toHaveBeenCalledWith('b-2', { limit: 10, offset: 10 });
  });
});

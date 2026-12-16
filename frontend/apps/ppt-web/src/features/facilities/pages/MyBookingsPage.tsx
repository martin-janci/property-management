/**
 * My Bookings Page (Epic 56: Facility Booking).
 *
 * Shows the current user's facility bookings.
 */

import type { BookingStatus, BookingWithDetails } from '@ppt/api-client';
import { cancelBooking, getMyBookings } from '@ppt/api-client';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useToast } from '../../../components';
import { bookingErrorMessage, pageLocally } from '../bookingUtils';
import { BookingList, CancelBookingDialog } from '../components';

const PAGE_SIZE = 10;

export function MyBookingsPage() {
  const { t } = useTranslation();
  const { showToast } = useToast();

  const [bookings, setBookings] = useState<BookingWithDetails[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(1);
  const [isLoading, setIsLoading] = useState(true);
  const [statusFilter, setStatusFilter] = useState<BookingStatus | undefined>();

  const [cancelDialogBooking, setCancelDialogBooking] = useState<BookingWithDetails | null>(null);
  const [isCancelling, setIsCancelling] = useState(false);

  // Monotonic request id: rapid page/filter changes can resolve out of order,
  // so only the latest getMyBookings response may write state.
  const requestSeq = useRef(0);

  const fetchBookings = async (currentPage: number = page, status?: BookingStatus) => {
    const requestId = ++requestSeq.current;
    setIsLoading(true);
    try {
      const offset = (currentPage - 1) * PAGE_SIZE;
      const response = await getMyBookings({
        status,
        limit: PAGE_SIZE,
        offset,
      });
      if (requestId !== requestSeq.current) return;
      // `GET /bookings/my` returns every booking of the user and ignores
      // `status` / `limit` / `offset`, so filter and page here.
      const matching = status
        ? response.items.filter((booking) => booking.status === status)
        : response.items;
      const paged = pageLocally(
        { items: matching, total: status ? matching.length : response.total },
        currentPage,
        PAGE_SIZE
      );
      setBookings(paged.items);
      setTotal(paged.total);
    } catch (error) {
      if (requestId !== requestSeq.current) return;
      showToast({
        type: 'error',
        title: t('facilities.bookings.loadFailed'),
        message: error instanceof Error ? error.message : t('facilities.errors.unexpected'),
      });
    } finally {
      if (requestId === requestSeq.current) {
        setIsLoading(false);
      }
    }
  };

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional trigger on page/statusFilter change
  useEffect(() => {
    fetchBookings(page, statusFilter);
  }, [page, statusFilter]);

  // Invalidate any in-flight request on unmount.
  useEffect(
    () => () => {
      requestSeq.current++;
    },
    []
  );

  const handleStatusFilter = (status?: BookingStatus) => {
    setStatusFilter(status);
    setPage(1); // Reset to first page when filter changes
  };

  const handleCancelClick = (id: string) => {
    const booking = bookings.find((b) => b.id === id);
    if (booking) {
      setCancelDialogBooking(booking);
    }
  };

  const handleCancelConfirm = async (reason?: string) => {
    if (!cancelDialogBooking) return;

    setIsCancelling(true);
    try {
      await cancelBooking(cancelDialogBooking.id, reason ? { reason } : undefined);
      // Refresh bookings with current page and filter
      await fetchBookings(page, statusFilter);
      setCancelDialogBooking(null);
    } catch (error) {
      showToast({
        type: 'error',
        title: t('facilities.bookings.cancelFailed'),
        message: bookingErrorMessage(error, t, t('facilities.errors.unexpected')),
      });
    } finally {
      setIsCancelling(false);
    }
  };

  const handlePageChange = (newPage: number) => {
    setPage(newPage);
  };

  return (
    <div className="max-w-4xl mx-auto px-4 py-8">
      <BookingList
        bookings={bookings}
        total={total}
        page={page}
        pageSize={PAGE_SIZE}
        isLoading={isLoading}
        isManager={false}
        title={t('facilities.bookings.myTitle')}
        onPageChange={handlePageChange}
        onStatusFilter={handleStatusFilter}
        onCancel={handleCancelClick}
      />

      {cancelDialogBooking && (
        <CancelBookingDialog
          bookingId={cancelDialogBooking.id}
          facilityName={cancelDialogBooking.facility_name}
          startTime={cancelDialogBooking.start_time}
          onConfirm={handleCancelConfirm}
          onCancel={() => setCancelDialogBooking(null)}
          isSubmitting={isCancelling}
        />
      )}
    </div>
  );
}

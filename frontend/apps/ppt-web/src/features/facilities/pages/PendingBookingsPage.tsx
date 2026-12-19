/**
 * Pending Bookings Page (Epic 56: Facility Booking).
 *
 * Shows pending bookings for manager approval.
 */

import type { BookingWithDetails } from '@ppt/api-client';
import {
  approveBooking,
  listFacilities,
  listPendingBookings,
  rejectBooking,
} from '@ppt/api-client';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useParams } from 'react-router-dom';
import { useToast } from '../../../components';
import { useAuth } from '../../../contexts';
import { isManagerRole } from '../../../routes/shared';
import { bookingErrorMessage, pageLocally } from '../bookingUtils';
import { BookingList, RejectBookingDialog } from '../components';

const PAGE_SIZE = 10;

export function PendingBookingsPage() {
  const { t } = useTranslation();
  const { buildingId } = useParams<{ buildingId: string }>();
  const { showToast } = useToast();
  const { user } = useAuth();
  const isManager = isManagerRole(user?.role);

  const [bookings, setBookings] = useState<BookingWithDetails[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(1);
  const [isLoading, setIsLoading] = useState(true);

  const [rejectDialogBooking, setRejectDialogBooking] = useState<BookingWithDetails | null>(null);
  const [isProcessing, setIsProcessing] = useState(false);

  // Monotonic request id: only the latest listPendingBookings response may
  // write state, so a slow response for a previous building/page cannot
  // overwrite the current one.
  const requestSeq = useRef(0);
  const lastBuildingId = useRef(buildingId);

  const refreshBookings = async (currentPage: number = page) => {
    if (!buildingId) return;

    const requestId = ++requestSeq.current;
    setIsLoading(true);
    try {
      const offset = (currentPage - 1) * PAGE_SIZE;
      // The booking rows carry only `facility_id`; resolve the names from the
      // building's facility list so the cards and the reject dialog can say
      // which facility is being approved. A failure here only loses the names.
      const [response, facilities] = await Promise.all([
        listPendingBookings(buildingId, {
          limit: PAGE_SIZE,
          offset,
        }),
        listFacilities(buildingId).catch((error): Awaited<ReturnType<typeof listFacilities>> => {
          // Degrade gracefully — the pending bookings still render without
          // resolved names — but don't swallow the failure silently: log it
          // so the outage leaves a trace like every other path in this page.
          console.error('Failed to resolve facility names for pending bookings:', error);
          return { items: [], total: 0 };
        }),
      ]);
      if (requestId !== requestSeq.current) return;
      const names = new Map(
        facilities.items.map((facility) => [facility.id, facility.name] as const)
      );
      // The endpoint returns every pending booking and ignores limit/offset.
      const paged = pageLocally(response, currentPage, PAGE_SIZE);
      setBookings(
        paged.items.map((booking) => ({
          ...booking,
          facility_name: booking.facility_name || names.get(booking.facility_id) || '',
        }))
      );
      setTotal(paged.total);
    } catch (error) {
      if (requestId !== requestSeq.current) return;
      showToast({
        type: 'error',
        title: t('facilities.bookings.loadPendingFailed'),
        message: error instanceof Error ? error.message : t('facilities.errors.unexpected'),
      });
    } finally {
      if (requestId === requestSeq.current) {
        setIsLoading(false);
      }
    }
  };

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional trigger on buildingId/page change
  useEffect(() => {
    // Switching building starts again from page 1 — otherwise page N of the
    // previous building is requested for the new one (often empty).
    if (lastBuildingId.current !== buildingId) {
      lastBuildingId.current = buildingId;
      if (page !== 1) {
        setPage(1);
        return;
      }
    }
    refreshBookings(page);
  }, [buildingId, page]);

  // Invalidate any in-flight request on unmount.
  useEffect(
    () => () => {
      requestSeq.current++;
    },
    []
  );

  const handleApprove = async (id: string) => {
    setIsProcessing(true);
    try {
      await approveBooking(id);
      await refreshBookings();
    } catch (error) {
      showToast({
        type: 'error',
        title: t('facilities.bookings.approveFailed'),
        message: bookingErrorMessage(error, t, t('facilities.errors.unexpected')),
      });
    } finally {
      setIsProcessing(false);
    }
  };

  const handleRejectClick = (id: string) => {
    const booking = bookings.find((b) => b.id === id);
    if (booking) {
      setRejectDialogBooking(booking);
    }
  };

  const handleRejectConfirm = async (reason: string) => {
    if (!rejectDialogBooking) return;

    setIsProcessing(true);
    try {
      await rejectBooking(rejectDialogBooking.id, { reason });
      await refreshBookings();
      setRejectDialogBooking(null);
    } catch (error) {
      showToast({
        type: 'error',
        title: t('facilities.bookings.rejectFailed'),
        message: bookingErrorMessage(error, t, t('facilities.errors.unexpected')),
      });
    } finally {
      setIsProcessing(false);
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
        isLoading={isLoading || isProcessing}
        isManager={isManager}
        title={t('facilities.bookings.pendingTitle')}
        onPageChange={handlePageChange}
        onApprove={handleApprove}
        onReject={handleRejectClick}
      />

      {bookings.length === 0 && !isLoading && (
        <div className="mt-4 p-4 bg-green-50 border border-green-200 rounded-md">
          <p className="text-green-700">{t('facilities.bookings.allCaughtUp')}</p>
        </div>
      )}

      {rejectDialogBooking && (
        <RejectBookingDialog
          bookingId={rejectDialogBooking.id}
          facilityName={rejectDialogBooking.facility_name}
          onConfirm={handleRejectConfirm}
          onCancel={() => setRejectDialogBooking(null)}
          isSubmitting={isProcessing}
        />
      )}
    </div>
  );
}

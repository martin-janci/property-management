/**
 * Facility booking helpers (Epic 56: Facility Booking).
 *
 * Small adapters between the hand-written `@ppt/api-client` facility types and
 * what the api-server actually sends/accepts.
 */

import type { BookingWithDetails } from '@ppt/api-client';
import type { TFunction } from 'i18next';

/**
 * The facility/booking list endpoints return the complete, unpaginated array
 * and ignore `limit` / `offset` (and any filter query). Slice locally so page
 * N shows page N instead of every row, and report the real total.
 *
 * A response that already fits one page is passed through untouched, so this
 * keeps working if the server starts honouring the paging parameters.
 */
export function pageLocally<T>(
  response: { items: T[]; total: number },
  page: number,
  pageSize: number
): { items: T[]; total: number } {
  if (response.items.length <= pageSize) return response;
  const start = (page - 1) * pageSize;
  return {
    items: response.items.slice(start, start + pageSize),
    total: response.items.length,
  };
}

/** Wire field is `attendees`; the client type calls it `attendees_count`. */
export function bookingAttendees(booking: BookingWithDetails): number | null {
  const wire = (booking as unknown as { attendees?: number | null }).attendees;
  return booking.attendees_count ?? wire ?? null;
}

/** Server error codes that have a translated, user-facing explanation. */
const BOOKING_ERROR_CODES = [
  'NOT_BOOKABLE',
  'BOOKING_TOO_LONG',
  'BOOKING_TOO_SOON',
  'BOOKING_TOO_FAR_AHEAD',
  'NOT_AVAILABLE',
  'INVALID_TIME',
  'INVALID_STATUS',
] as const;

/**
 * Readable message for a failed booking request. Prefers a translation keyed
 * by the server's machine-readable `code` (when the thrown error carries one),
 * then the server message, then `fallback`.
 */
export function bookingErrorMessage(error: unknown, t: TFunction, fallback: string): string {
  const code = (error as { code?: unknown } | null)?.code;
  if (typeof code === 'string' && (BOOKING_ERROR_CODES as readonly string[]).includes(code)) {
    return t(`facilities.bookings.errorCodes.${code}`);
  }
  return error instanceof Error && error.message ? error.message : fallback;
}

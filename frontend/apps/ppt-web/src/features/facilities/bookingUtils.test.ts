/// <reference types="vitest/globals" />
import type { BookingWithDetails } from '@ppt/api-client';
import type { TFunction } from 'i18next';
import { bookingAttendees, bookingErrorMessage, pageLocally } from './bookingUtils';

const t = ((key: string) => key) as unknown as TFunction;

describe('pageLocally', () => {
  const items = Array.from({ length: 25 }, (_, i) => i);

  it('slices an unpaginated server response and reports the real total', () => {
    expect(pageLocally({ items, total: 25 }, 2, 10)).toEqual({
      items: [10, 11, 12, 13, 14, 15, 16, 17, 18, 19],
      total: 25,
    });
    expect(pageLocally({ items, total: 25 }, 3, 10).items).toEqual([20, 21, 22, 23, 24]);
  });

  it('passes through a response that already fits one page', () => {
    const response = { items: [1, 2, 3], total: 42 };
    expect(pageLocally(response, 2, 10)).toBe(response);
  });
});

describe('bookingAttendees', () => {
  it('reads the wire field `attendees` when `attendees_count` is absent', () => {
    expect(bookingAttendees({ attendees: 4 } as unknown as BookingWithDetails)).toBe(4);
    expect(bookingAttendees({ attendees_count: 2 } as BookingWithDetails)).toBe(2);
    expect(bookingAttendees({} as BookingWithDetails)).toBeNull();
  });
});

describe('bookingErrorMessage', () => {
  it('translates a known server error code', () => {
    const error = Object.assign(new Error('Bookings are limited to 2 hours'), {
      code: 'BOOKING_TOO_LONG',
    });
    expect(bookingErrorMessage(error, t, 'fallback')).toBe(
      'facilities.bookings.errorCodes.BOOKING_TOO_LONG'
    );
  });

  it('falls back to the server message, then to the fallback', () => {
    expect(bookingErrorMessage(new Error('boom'), t, 'fallback')).toBe('boom');
    expect(bookingErrorMessage(Object.assign(new Error('x'), { code: 'DB_ERROR' }), t, 'f')).toBe(
      'x'
    );
    expect(bookingErrorMessage('nope', t, 'fallback')).toBe('fallback');
  });
});

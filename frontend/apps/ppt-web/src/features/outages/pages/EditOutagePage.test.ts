/// <reference types="vitest/globals" />
/**
 * Regression: the edit form prefilled `datetime-local` inputs with
 * `toISOString().slice(0, 16)` (UTC wall time). The input treats its value as
 * local time, so every save shifted the schedule by the UTC offset. The
 * prefill must round-trip: parsing the input value as local time yields the
 * original instant.
 */

import { formatDateTimeLocalInput } from '@ppt/shared';
import { describe, expect, it } from 'vitest';

describe('formatDateTimeLocalInput', () => {
  it('formats in local wall-clock time and round-trips to the same instant', () => {
    const iso = '2026-12-01T10:00:00Z';
    const value = formatDateTimeLocalInput(iso);
    expect(value).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/);
    // `new Date('YYYY-MM-DDTHH:mm')` parses as local time — same as the input.
    expect(new Date(value).toISOString()).toBe('2026-12-01T10:00:00.000Z');
  });

  it('returns an empty string for an unparseable timestamp', () => {
    expect(formatDateTimeLocalInput('not-a-date')).toBe('');
  });

  it('returns an empty string for a missing timestamp', () => {
    expect(formatDateTimeLocalInput(undefined)).toBe('');
    expect(formatDateTimeLocalInput(null)).toBe('');
  });
});

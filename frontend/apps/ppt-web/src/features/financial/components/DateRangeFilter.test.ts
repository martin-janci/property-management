/// <reference types="vitest/globals" />
/**
 * DateRangeFilter preset dates must be computed in the LOCAL calendar.
 *
 * Previously presets used `toISOString().split('T')[0]`, which is UTC: in a
 * UTC+ zone (Europe/Bratislava) the local month/quarter/year start at midnight
 * serialized as the previous day (e.g. year → `2025-12-31`).
 */
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { toLocalIsoDate } from '../utils/formatting';
import { getPresetDates } from './DateRangeFilter';

const ORIGINAL_TZ = process.env.TZ;

describe('DateRangeFilter presets (UTC+ zone)', () => {
  beforeAll(() => {
    process.env.TZ = 'Europe/Bratislava';
  });
  afterAll(() => {
    process.env.TZ = ORIGINAL_TZ;
  });

  // 15 May 2026, 00:30 local time.
  const today = () => new Date(2026, 4, 15, 0, 30);

  it('toLocalIsoDate formats local midnight as the same calendar day', () => {
    expect(toLocalIsoDate(new Date(2026, 0, 1))).toBe('2026-01-01');
  });

  it('year preset starts on Jan 1', () => {
    expect(getPresetDates('year', today())).toEqual({ start: '2026-01-01', end: '2026-05-15' });
  });

  it('quarter preset starts on the first day of the quarter', () => {
    expect(getPresetDates('quarter', today()).start).toBe('2026-04-01');
  });

  it('month preset starts on the first day of the month', () => {
    expect(getPresetDates('month', today()).start).toBe('2026-05-01');
  });

  it('today preset is the local calendar day', () => {
    expect(getPresetDates('today', today())).toEqual({ start: '2026-05-15', end: '2026-05-15' });
  });
});

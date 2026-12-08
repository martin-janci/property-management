/// <reference types="vitest/globals" />
/**
 * Gap 2.7: facility cards must show capacity and hourly fee. The list endpoint
 * now returns both on `FacilitySummary`; the card renders them (and hides them
 * when absent instead of printing a stray `0`).
 */

import type { FacilitySummary } from '@ppt/api-client';
import { render, screen } from '@testing-library/react';
import { FacilityCard } from './FacilityCard';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key}:${JSON.stringify(opts)}` : key,
  }),
}));

const base: FacilitySummary = {
  id: 'f-1',
  building_id: 'b-1',
  name: 'Gym',
  facility_type: 'gym',
  description: null,
  location: null,
  capacity: null,
  is_active: true,
  is_bookable: true,
  requires_approval: false,
  hourly_fee: null,
  photos: [],
};

describe('FacilityCard capacity / fee (gap 2.7)', () => {
  it('shows capacity and hourly fee when present', () => {
    render(<FacilityCard facility={{ ...base, capacity: 12, hourly_fee: '5.00' }} />);
    expect(screen.getByText('facilities.card.capacity:{"count":12}')).toBeInTheDocument();
    expect(screen.getByText('facilities.card.perHour:{"fee":"5.00"}')).toBeInTheDocument();
  });

  it('hides capacity and fee when absent or zero capacity', () => {
    const { container } = render(<FacilityCard facility={{ ...base, capacity: 0 }} />);
    expect(screen.queryByText(/facilities\.card\.capacity/)).toBeNull();
    expect(screen.queryByText(/facilities\.card\.perHour/)).toBeNull();
    expect(container.textContent).not.toMatch(/(^|\D)0(\D|$)/);
  });
});

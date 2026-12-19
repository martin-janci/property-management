/**
 * MetersScreen — hardcoded-string i18n regression test
 * (code-review-mobile-rn-meters-hardcoded-label).
 *
 * The meters list card rendered two UI strings as hardcoded English literals —
 * the "Last reading:" label and the "— no reading yet" placeholder — even
 * though react-i18next was already wired for the screen's title and empty
 * states (and its sibling MeterDetailScreen had already been localised, see
 * MeterDetailScreen.i18n.test.tsx). This suite locks the contract: both
 * strings now flow through a `meters.*` key via `t()`, and the keys resolve to
 * real, locale-distinct copy.
 *
 * Two layers, mirroring MeterDetailScreen.i18n.test.tsx:
 *  1. Render layer — `src/test/setup.ts` mocks react-i18next so `t(key) => key`.
 *     We assert the screen renders the i18n KEYS and that the OLD hardcoded
 *     English literals are gone.
 *  2. Resource layer — the locale JSON files carry translated, locale-distinct
 *     values for those keys.
 */

import { render, screen } from '@testing-library/react-native';
import cs from '../../locales/cs.json';
import de from '../../locales/de.json';
import en from '../../locales/en.json';
import hu from '../../locales/hu.json';
import pl from '../../locales/pl.json';
import sk from '../../locales/sk.json';
import { MetersScreen } from './MetersScreen';

jest.mock('./useMyMeters', () => ({
  useMyMeters: jest.fn(),
}));

jest.mock('../../i18n/format', () => ({
  formatDate: jest.fn((value: string | number | Date) => new Date(value).toLocaleDateString('de')),
}));

const mockUseMyMeters = jest.requireMock('./useMyMeters').useMyMeters as jest.Mock;

function mockMeters(meters: unknown[]) {
  mockUseMyMeters.mockReturnValue({
    data: { unitIds: ['u-1'], meters },
    isLoading: false,
    error: null,
    refetch: jest.fn(),
    isFetching: false,
  });
}

describe('MetersScreen hardcoded-string i18n', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('renders the meters.lastReadingLabel key, not the hardcoded "Last reading:" literal', async () => {
    mockMeters([
      {
        id: 'm-1',
        meter_number: 'CW-001',
        meter_type: 'cold_water',
        unit_of_measure: 'm³',
        current_reading: '142.4',
        last_reading_date: '2026-03-31',
      },
    ]);
    await render(<MetersScreen />);

    expect(screen.getByText(/meters\.lastReadingLabel/)).toBeTruthy();
    expect(screen.queryByText(/Last reading:/)).toBeNull();
  });

  it('renders the meters.noReadingYet key when a meter has no reading', async () => {
    mockMeters([{ id: 'm-2', meter_number: 'CW-002', meter_type: 'cold_water' }]);
    await render(<MetersScreen />);

    expect(screen.getByText(/meters\.noReadingYet/)).toBeTruthy();
    expect(screen.queryByText(/no reading yet/)).toBeNull();
  });
});

describe('meters list keys resolve to real, locale-distinct translations', () => {
  it('en carries the expected English copy', () => {
    expect(en.meters.lastReadingLabel).toBe('Last reading:');
    expect(en.meters.noReadingYet).toBe('— no reading yet');
  });

  it('every locale defines the keys with real translations', () => {
    for (const locale of [sk, cs, de, hu, pl]) {
      for (const key of ['lastReadingLabel', 'noReadingYet'] as const) {
        expect(typeof locale.meters[key]).toBe('string');
        expect(locale.meters[key].length).toBeGreaterThan(0);
      }
      // Real translations, not English copies left behind.
      expect(locale.meters.lastReadingLabel).not.toBe(en.meters.lastReadingLabel);
      expect(locale.meters.noReadingYet).not.toBe(en.meters.noReadingYet);
    }
  });
});

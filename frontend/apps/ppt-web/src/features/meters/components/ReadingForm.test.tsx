/**
 * ReadingForm component tests.
 *
 * Regression: a blank or non-numeric reading value must NOT be silently
 * coerced to 0 and submitted. An empty/invalid entry is a validation error;
 * a genuine typed `0` is a distinct, valid value.
 */

/// <reference types="vitest/globals" />
import { fireEvent, render, screen } from '@testing-library/react';
import type { Meter } from '../types';
import { ReadingForm } from './ReadingForm';

// Mock useTranslation — return the key so assertions are locale-independent.
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

// Mock the OCR hook. Most tests exercise the manual-entry path, but the OCR
// feedback tests below need to vary the hook's error state per test, so the
// returned object lives in a mutable holder the tests can reassign.
const ocrHook = vi.hoisted(() => ({
  current: {
    process: vi.fn(),
    correctAndSubmit: vi.fn(),
    isProcessing: false,
    processingError: null as Error | null,
    correctionError: null as Error | null,
    reset: vi.fn(),
  },
}));

function resetOcrHook() {
  ocrHook.current = {
    process: vi.fn(),
    correctAndSubmit: vi.fn(),
    isProcessing: false,
    processingError: null,
    correctionError: null,
    reset: vi.fn(),
  };
}

vi.mock('../hooks', () => ({
  useOcrMeterReading: () => ocrHook.current,
}));

function makeMeter(overrides: Partial<Meter> = {}): Meter {
  return {
    id: 'meter-1',
    organizationId: 'org-1',
    buildingId: 'building-1',
    meterType: 'electricity',
    serialNumber: 'SN-123',
    unit: 'kWh',
    isActive: true,
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
    ...overrides,
  };
}

const VALUE_INPUT = 'spinbutton';
const SUBMIT = 'meters.form.submitReading';
const REQUIRED_ERROR = 'meters.form.errors.valueRequired';

describe('ReadingForm value validation', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetOcrHook();
  });

  it('does not submit a blank value silently coerced to 0', () => {
    const onSubmit = vi.fn();
    render(<ReadingForm meter={makeMeter()} onSubmit={onSubmit} onCancel={vi.fn()} />);

    // The field starts empty (no last reading) and is left untouched.
    expect(screen.getByRole(VALUE_INPUT)).toHaveValue(null);

    fireEvent.click(screen.getByRole('button', { name: SUBMIT }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText(REQUIRED_ERROR)).toBeInTheDocument();
  });

  it('shows a required error when a value is entered then cleared', () => {
    const onSubmit = vi.fn();
    render(<ReadingForm meter={makeMeter()} onSubmit={onSubmit} onCancel={vi.fn()} />);

    const input = screen.getByRole(VALUE_INPUT);
    fireEvent.change(input, { target: { value: '42' } });
    fireEvent.change(input, { target: { value: '' } });

    fireEvent.click(screen.getByRole('button', { name: SUBMIT }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText(REQUIRED_ERROR)).toBeInTheDocument();
  });

  it('submits a genuine 0 as a valid reading (distinct from empty)', () => {
    const onSubmit = vi.fn();
    render(<ReadingForm meter={makeMeter()} onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(screen.getByRole(VALUE_INPUT), { target: { value: '0' } });
    fireEvent.click(screen.getByRole('button', { name: SUBMIT }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit).toHaveBeenCalledWith(expect.objectContaining({ value: 0 }));
  });

  it('submits a valid numeric reading', () => {
    const onSubmit = vi.fn();
    render(<ReadingForm meter={makeMeter()} onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(screen.getByRole(VALUE_INPUT), { target: { value: '150.5' } });
    fireEvent.click(screen.getByRole('button', { name: SUBMIT }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit).toHaveBeenCalledWith(expect.objectContaining({ value: 150.5 }));
  });
});

const PROCESSING_FAILED = 'meters.ocr.processingFailed';
const CORRECTION_FAILED = 'meters.ocr.correctionFailed';

describe('ReadingForm OCR failure feedback', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetOcrHook();
  });

  // Characterization: an OCR *extraction* failure is surfaced to the user via
  // an error banner with a manual-entry fallback hint (not swallowed silently).
  it('shows an error banner when OCR extraction fails', () => {
    ocrHook.current.processingError = new Error('boom');

    render(<ReadingForm meter={makeMeter()} enableOcr onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByText(PROCESSING_FAILED)).toBeInTheDocument();
  });

  // Regression: an OCR *correction* submission failure used to be swallowed
  // entirely — the component never consumed `correctionError`, so the user got
  // no feedback (and the floating promise produced an unhandled rejection).
  // The correction error must now surface its own banner.
  it('shows an error banner when an OCR correction submit fails', () => {
    ocrHook.current.correctionError = new Error('invalid correction');

    render(<ReadingForm meter={makeMeter()} enableOcr onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByText(CORRECTION_FAILED)).toBeInTheDocument();
  });

  // No error state → neither banner is rendered.
  it('renders no OCR error banners when there is no OCR error', () => {
    render(<ReadingForm meter={makeMeter()} enableOcr onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.queryByText(PROCESSING_FAILED)).not.toBeInTheDocument();
    expect(screen.queryByText(CORRECTION_FAILED)).not.toBeInTheDocument();
  });
});

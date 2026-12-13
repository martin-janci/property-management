/// <reference types="vitest/globals" />
/**
 * PromptDialog — the accessible, translatable replacement for window.prompt().
 *
 * Regression guard: when a caller omits `confirmLabel` / `cancelLabel`, the
 * default button text must route through the i18n layer (`common.confirm` /
 * `common.cancel`) rather than falling back to hardcoded English. A previous
 * version defaulted the props to the literal strings `'Confirm'` / `'Cancel'`,
 * which made the `?? t(...)` fallback dead code and shipped English to every
 * locale.
 */
import { render, screen } from '@testing-library/react';
import { PromptDialog } from './PromptDialog';

// Mock i18n so `t(key)` echoes the key — lets us assert the label was resolved
// through the translation layer and not a hardcoded English literal.
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (k: string) => k }) }));

const baseProps = {
  isOpen: true as const,
  title: 'Title',
  message: 'Message',
  onConfirm: () => {},
  onCancel: () => {},
};

describe('PromptDialog default labels', () => {
  it('routes the default confirm/cancel labels through i18n', () => {
    render(<PromptDialog {...baseProps} />);
    // Resolved via the translation layer, not the dead English fallback.
    expect(screen.getByRole('button', { name: 'common.confirm' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'common.cancel' })).toBeInTheDocument();
    // The old hardcoded English defaults must be gone.
    expect(screen.queryByRole('button', { name: 'Confirm' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Cancel' })).not.toBeInTheDocument();
  });

  it('still honours explicit labels when provided', () => {
    render(
      <PromptDialog
        {...baseProps}
        confirmLabel="Submit"
        cancelLabel="Dismiss"
        requireValue={false}
      />
    );
    expect(screen.getByRole('button', { name: 'Submit' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Dismiss' })).toBeInTheDocument();
  });
});

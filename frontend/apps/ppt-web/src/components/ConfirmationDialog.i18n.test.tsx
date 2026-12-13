/// <reference types="vitest/globals" />
/**
 * ConfirmationDialog i18n regression tests.
 *
 * The confirm button's loading text used to be a hardcoded 'Processing...'
 * with no translation and no override. It now reads the shared
 * `common.processing` translation and accepts a `loadingLabel` prop escape
 * hatch. These tests lock in both behaviours.
 *
 * The confirm/cancel button labels had the same defect: omitted labels fell
 * back to hardcoded English literals ('Confirm' / 'Cancel') that rendered
 * verbatim in every locale. They now default through the shared
 * `common.confirm` / `common.cancel` translations while still honouring an
 * explicit label override.
 */

import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import sk from '../../messages/sk.json';
import { ConfirmationDialog } from './ConfirmationDialog';

describe('ConfirmationDialog i18n', () => {
  const baseProps = {
    isOpen: true,
    title: 'Confirm Action',
    message: 'Are you sure you want to proceed?',
    onConfirm: vi.fn(),
    onCancel: vi.fn(),
  };

  it('renders the translated loading label (not a bare i18n key) while loading', () => {
    render(<ConfirmationDialog {...baseProps} confirmLabel="Delete" isLoading />);

    // Resolves via common.processing -> English bundle ("Processing...").
    expect(screen.getByText('Processing...')).toBeInTheDocument();
    // The raw key must never leak into the UI.
    expect(screen.queryByText('common.processing')).not.toBeInTheDocument();
    // The idle confirm label is replaced while loading.
    expect(screen.queryByText('Delete')).not.toBeInTheDocument();
  });

  it('honours the loadingLabel prop escape hatch', () => {
    render(<ConfirmationDialog {...baseProps} isLoading loadingLabel="Saving…" />);

    expect(screen.getByText('Saving…')).toBeInTheDocument();
    expect(screen.queryByText('Processing...')).not.toBeInTheDocument();
  });

  it('shows the confirm label (not the loading label) when idle', () => {
    render(<ConfirmationDialog {...baseProps} confirmLabel="Delete" />);

    expect(screen.getByText('Delete')).toBeInTheDocument();
    expect(screen.queryByText('Processing...')).not.toBeInTheDocument();
  });

  it('falls back to the translated confirm/cancel labels when omitted (not bare keys)', () => {
    render(<ConfirmationDialog {...baseProps} />);

    // Resolves via common.confirm / common.cancel -> English bundle.
    expect(screen.getByRole('button', { name: 'Confirm' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeInTheDocument();
    // The raw keys must never leak into the UI.
    expect(screen.queryByText('common.confirm')).not.toBeInTheDocument();
    expect(screen.queryByText('common.cancel')).not.toBeInTheDocument();
  });

  it('localizes the omitted confirm/cancel labels instead of rendering English literals', async () => {
    // Register and switch to the Slovak bundle so a hardcoded English default
    // would be visibly wrong. Restore English afterwards.
    i18n.addResourceBundle('sk', 'translation', sk, true, true);
    await i18n.changeLanguage('sk');
    try {
      render(<ConfirmationDialog {...baseProps} />);

      // common.confirm / common.cancel in sk.json.
      expect(screen.getByRole('button', { name: 'Potvrdiť' })).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Zrušiť' })).toBeInTheDocument();
      // The old hardcoded English defaults must not survive translation.
      expect(screen.queryByText('Confirm')).not.toBeInTheDocument();
      expect(screen.queryByText('Cancel')).not.toBeInTheDocument();
    } finally {
      await i18n.changeLanguage('en');
    }
  });

  it('still honours explicit confirm/cancel label overrides', () => {
    render(<ConfirmationDialog {...baseProps} confirmLabel="Publish" cancelLabel="Discard" />);

    expect(screen.getByRole('button', { name: 'Publish' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Discard' })).toBeInTheDocument();
  });
});

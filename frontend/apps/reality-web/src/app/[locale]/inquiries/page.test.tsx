/**
 * Inquiries page — cancel-inquiry mutation failure/pending handling
 * (code-review: reality-web inquiry cancel no-error).
 *
 * `handleCancel` used to fire `cancelInquiry.mutate(id)` and immediately
 * `setShowCancelConfirm(false)`, closing the confirm dialog regardless of the
 * outcome. On a failed cancel (network / 4xx / 5xx / race) the dialog vanished
 * and the card still showed the inquiry active — the user believed it was
 * cancelled and got no feedback.
 *
 * These tests pin the fixed behaviour: on rejection the confirm dialog stays
 * open, an error is surfaced, and the inquiry is NOT shown as cancelled; while
 * the mutation is in flight the confirm button is disabled and shows a pending
 * label. Against the old fire-and-forget implementation the confirm dialog
 * closes synchronously, so the "dialog still open" and "pending label"
 * assertions fail.
 *
 * `useCancelInquiry` is backed by a real `@tanstack/react-query` `useMutation`
 * so the reject/pending state transitions actually re-render the component,
 * exactly as they do in production.
 */
/// <reference types="vitest/globals" />

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const myInquiriesMock = vi.fn();
// Mutable mutation fn so each test decides whether the cancel resolves,
// rejects, or stays pending.
const cancelMutationFn = vi.fn();

vi.mock('@ppt/reality-api-client', async () => {
  const { useMutation } = await import('@tanstack/react-query');
  return {
    useMyInquiries: (...args: unknown[]) => myInquiriesMock(...args),
    useCancelInquiry: () => useMutation({ mutationFn: (id: string) => cancelMutationFn(id) }),
  };
});

vi.mock('@/components/auth', () => ({
  ProtectedRoute: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));

import InquiriesPage from './page';

function renderPage() {
  const queryClient = new QueryClient({
    defaultOptions: { mutations: { retry: false }, queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={queryClient}>
      <InquiriesPage />
    </QueryClientProvider>
  );
}

function makeInquiry(overrides: Record<string, unknown> = {}) {
  return {
    id: 'inq-1',
    listingId: 'l-1',
    listingTitle: 'Beautiful Apartment',
    type: 'viewing_request',
    status: 'pending',
    message: 'Can I view this on Saturday?',
    createdAt: '2026-01-01T00:00:00Z',
    ...overrides,
  };
}

describe('InquiriesPage — cancel mutation failure handling', () => {
  beforeEach(() => {
    myInquiriesMock.mockReset();
    cancelMutationFn.mockReset();
  });

  it('keeps the confirm dialog open and surfaces an error when cancel fails', async () => {
    myInquiriesMock.mockReturnValue({
      data: { data: [makeInquiry()], totalPages: 1 },
      isLoading: false,
      error: null,
    });
    cancelMutationFn.mockRejectedValue(new Error('network'));

    const { container } = renderPage();

    // Open the confirm dialog, then attempt the (failing) cancel.
    fireEvent.click(screen.getByRole('button', { name: 'cancelInquiry' }));
    fireEvent.click(screen.getByRole('button', { name: 'cancelYes' }));

    // An error must be surfaced to the user...
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    // ...the confirm dialog must stay open so the user can retry (the "No"
    // button only exists while the dialog is open — the old fire-and-forget
    // close removed it immediately)...
    expect(screen.getByRole('button', { name: 'cancelNo' })).toBeInTheDocument();
    // ...and the inquiry must NOT be presented as cancelled.
    const badge = container.querySelector('.status-badge');
    expect(badge?.textContent).toBe('status.pending');
  });

  it('disables the confirm button and shows a pending label while in flight', async () => {
    myInquiriesMock.mockReturnValue({
      data: { data: [makeInquiry()], totalPages: 1 },
      isLoading: false,
      error: null,
    });
    // Never resolves → the mutation stays pending.
    cancelMutationFn.mockReturnValue(new Promise(() => {}));

    renderPage();

    fireEvent.click(screen.getByRole('button', { name: 'cancelInquiry' }));
    fireEvent.click(screen.getByRole('button', { name: 'cancelYes' }));

    const pendingButton = await screen.findByRole('button', { name: 'cancelling' });
    expect(pendingButton).toBeDisabled();
  });
});

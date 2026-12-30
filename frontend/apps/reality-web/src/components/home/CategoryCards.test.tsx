/**
 * CategoryCards — query-state tests.
 *
 * Regression for the silent-on-error bug: the homepage category section wired
 * `if (error || !categories?.length) return null`, so a failing
 * `/api/v1/listings/categories` fetch collapsed an above-the-fold section to
 * nothing with zero user feedback. The fix renders the shared `ErrorState`
 * primitive (role="alert" + a retry button wired to the query's refetch) on the
 * error branch instead of returning null.
 *
 * These tests render the REAL CategoryCards, mocking only the data boundary
 * (`fetch`). `useTranslations` is mocked (src/test/setup.tsx) to echo the key,
 * so the retry button label is the literal key `retry`.
 */
/// <reference types="vitest/globals" />

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CategoryCards } from './CategoryCards';

function categoriesPayload() {
  return [
    { type: 'apartment', label: 'Apartments', count: 1200 },
    { type: 'house', label: 'Houses', count: 340 },
  ];
}

function renderCategories() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <CategoryCards />
    </QueryClientProvider>
  );
}

describe('CategoryCards — query states', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('renders an error state with a retry action when the category query fails', async () => {
    const fetchMock = vi.fn(() =>
      Promise.resolve({ ok: false, status: 500, json: async () => ({}) })
    );
    vi.stubGlobal('fetch', fetchMock);

    const { container } = renderCategories();

    await waitFor(() => expect(container.querySelector('.skeleton-card')).toBeNull());

    // The shared ErrorState primitive renders role="alert" + a retry button.
    const alert = await screen.findByRole('alert');
    expect(alert).toBeInTheDocument();
    const retry = await screen.findByRole('button', { name: 'retry' });

    // Retry re-issues the categories fetch.
    const callsBefore = fetchMock.mock.calls.length;
    fireEvent.click(retry);
    await waitFor(() => expect(fetchMock.mock.calls.length).toBeGreaterThan(callsBefore));
  });

  it('renders category cards (and no alert) when the query succeeds', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve({ ok: true, status: 200, json: async () => categoriesPayload() }))
    );

    renderCategories();

    expect(await screen.findByText('Apartments')).toBeInTheDocument();
    expect(screen.getByText('Houses')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows skeleton cards while loading', () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => new Promise(() => {}))
    );

    const { container } = renderCategories();

    expect(container.querySelectorAll('.skeleton-card').length).toBe(6);
  });
});

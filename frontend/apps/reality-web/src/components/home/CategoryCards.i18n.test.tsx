/**
 * Regression test for the CategoryCards number-formatting i18n gap
 * (code-review-reality-web-categorycards-tolocalestring-no-locale).
 *
 * The category card listing count was rendered with bare
 * `category.count.toLocaleString()` — no locale argument — which silently
 * follows the Node/browser runtime locale rather than the visitor's active
 * next-intl locale. A DE visitor therefore saw EN-grouped counts (`1,200`)
 * instead of the German grouping (`1.200`).
 *
 * The fix routes the count through `@/lib/format` `formatNumber(count, locale)`
 * with the active locale from `useLocale()`. This test renders CategoryCards
 * under the German locale and asserts German grouping (`1.200`), so it fails
 * against the pre-fix component (which emitted runtime-default formatting
 * regardless of locale) and passes after.
 */
/// <reference types="vitest/globals" />

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CategoryCards } from './CategoryCards';

// Drive the component under the German locale so locale-correct grouping
// (`1.200`) is observable and distinguishable from the English default
// (`1,200`). `t` interpolates `{count}` so the formatted number is rendered.
vi.mock('next-intl', () => ({
  useTranslations: () => (key: string, values?: Record<string, unknown>) =>
    values && 'count' in values ? `${values.count} listings` : key,
  useLocale: () => 'de',
}));

function categoriesPayload() {
  return [{ type: 'apartment', label: 'Apartments', count: 1200 }];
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

describe('CategoryCards i18n (listing count formatting)', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('groups the listing count for the active locale, not the runtime default', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve({ ok: true, status: 200, json: async () => categoriesPayload() }))
    );

    renderCategories();

    // German grouping uses `.` as the thousands separator (`1.200`). The
    // pre-fix bare `toLocaleString()` emitted the runtime default (`1,200`
    // under en-* / C locale), so this assertion pins the locale-aware path.
    await waitFor(() => expect(screen.getByText('1.200 listings')).toBeInTheDocument());
    expect(screen.queryByText('1,200 listings')).toBeNull();
  });
});

/**
 * ComparisonUrlHandler Tests
 *
 * Regression guard for the shared-comparison 404 bug (Epic 51 Story 51.3):
 * the handler used to fetch a non-existent Next.js route `/api/listings/${id}`,
 * so every shared comparison URL 404'd and silently rendered the error state.
 * The fix routes the fetch through reality-server's canonical endpoint
 * `${getApiBase()}/api/v1/listings/${id}`.
 */

import type { ListingSummary } from '@ppt/reality-api-client';
import { render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const addToComparison = vi.fn();

// Mock the comparison context: empty comparison so the loader runs.
vi.mock('../../lib/comparison-context', () => ({
  useComparison: () => ({ listings: [], addToComparison }),
}));

// Pin getApiBase so the asserted URL is deterministic in jsdom.
vi.mock('../../lib/env', () => ({
  getApiBase: () => 'https://api.test',
}));

// Stub next-intl so the component's localized strings resolve in jsdom
// without a NextIntlClientProvider. The handler renders t('loading') /
// t('loadError'); returning the key keeps the i18n wiring under test.
vi.mock('next-intl', () => ({
  useTranslations: () => (key: string) => `comparison.${key}`,
}));

import { ComparisonUrlHandler } from './ComparisonUrlHandler';

const mockListing: ListingSummary = {
  id: 'abc',
  slug: 'abc-listing',
  title: 'Listing abc',
  price: 100000,
  currency: 'EUR',
  transactionType: 'sale',
  propertyType: 'apartment',
  status: 'active',
  area: 60,
  rooms: 2,
  floor: 1,
  address: { city: 'Bratislava', district: 'Old Town', country: 'Slovakia' },
  isFavorite: false,
  isFeatured: false,
  createdAt: '2024-01-01T00:00:00Z',
  updatedAt: '2024-01-01T00:00:00Z',
} as ListingSummary;

describe('ComparisonUrlHandler', () => {
  beforeEach(() => {
    addToComparison.mockReset();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('fetches each shared listing via the canonical /api/v1/listings path', async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => mockListing,
    });
    vi.stubGlobal('fetch', fetchMock);

    render(<ComparisonUrlHandler sharedIds={['abc']} />);

    await waitFor(() => expect(fetchMock).toHaveBeenCalled());

    const calledUrl = fetchMock.mock.calls[0][0] as string;
    // Regression bar: the wrong URL (/api/listings/abc) silently 404'd.
    expect(calledUrl).toBe('https://api.test/api/v1/listings/abc');
    expect(calledUrl).toMatch(/\/api\/v1\/listings\/abc$/);

    await waitFor(() => expect(addToComparison).toHaveBeenCalledWith(mockListing));
  });

  it('renders the error state when the upstream listing 404s', async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: false,
      status: 404,
      json: async () => ({}),
    });
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<ComparisonUrlHandler sharedIds={['missing']} />);

    await waitFor(() => expect(screen.getByRole('alert')).toBeInTheDocument());
    expect(addToComparison).not.toHaveBeenCalled();
  });

  it('degrades gracefully: one bad id is dropped, the good ones still load', async () => {
    // Regression bar for the all-or-nothing bug: `Promise.all` used to reject
    // on the first failure, so a single stale/missing id blanked the entire
    // shared comparison. The good listings must survive.
    const goodA = { ...mockListing, id: 'good-a', slug: 'good-a' };
    const goodB = { ...mockListing, id: 'good-b', slug: 'good-b' };

    const fetchMock = vi.fn(async (url: string) => {
      if (url.endsWith('/bad')) {
        return { ok: false, status: 404, json: async () => ({}) };
      }
      const id = url.endsWith('/good-a') ? goodA : goodB;
      return { ok: true, status: 200, json: async () => id };
    });
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<ComparisonUrlHandler sharedIds={['good-a', 'bad', 'good-b']} />);

    // Both good listings are added despite the bad id in the middle.
    await waitFor(() => expect(addToComparison).toHaveBeenCalledWith(goodA));
    await waitFor(() => expect(addToComparison).toHaveBeenCalledWith(goodB));

    // The bad id is dropped — it is never handed to the comparison. Every
    // added listing is one of the two good ones (guard against the harness
    // re-running the effect since the mocked context stays empty).
    for (const [added] of addToComparison.mock.calls) {
      expect(['good-a', 'good-b']).toContain(added.id);
    }

    // The comparison is usable, so the error state must NOT blank it out.
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('rejects a malformed 200 body at the boundary instead of trusting it', async () => {
    // Regression bar for the unchecked `response.json() as ListingSummary`
    // cast: a 200 carrying a partial/garbage body (here: missing title + a
    // non-object address) must be dropped at the API boundary, never handed to
    // the comparison, mirroring the detail path's `parseListingDetail` guard.
    const fetchMock = vi.fn(async (url: string) => {
      if (url.endsWith('/bad')) {
        // Well-formed 200 envelope, but not a renderable ListingSummary.
        return { ok: true, status: 200, json: async () => ({ id: 'bad', address: 'oops' }) };
      }
      return {
        ok: true,
        status: 200,
        json: async () => ({ ...mockListing, id: 'good', slug: 'good' }),
      };
    });
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<ComparisonUrlHandler sharedIds={['bad', 'good']} />);

    // The good listing loads; the malformed one is dropped.
    await waitFor(() =>
      expect(addToComparison).toHaveBeenCalledWith(expect.objectContaining({ id: 'good' }))
    );
    for (const [added] of addToComparison.mock.calls) {
      expect(added.id).toBe('good');
    }
    // A partial success is still usable, so no error state.
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('logs a sanitized message, never the raw error carrier, for a failed shared listing', async () => {
    // An api-client / fetch-wrapper rejection embeds the originating request
    // (including its body) on carrier fields like `config.data`. Logging the
    // raw error object would serialize that secret-bearing payload to the
    // console. The handler must log only a safe message string.
    const secret = 'SECRET-REQUEST-BODY-TOKEN';
    const leaky = new Error('Request failed');
    // Simulate the carrier fields an axios/fetch-wrapper rejection hangs off.
    (leaky as unknown as { config: { data: string } }).config = { data: secret };

    const fetchMock = vi.fn().mockRejectedValue(leaky);
    vi.stubGlobal('fetch', fetchMock);
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<ComparisonUrlHandler sharedIds={['leaky']} />);

    await waitFor(() => expect(errorSpy).toHaveBeenCalled());

    // Isolate the handler's own diagnostic from any React/jsdom console noise.
    const logged = errorSpy.mock.calls.filter(
      (c) => typeof c[0] === 'string' && c[0].startsWith('Error loading shared listing')
    );
    expect(logged.length).toBeGreaterThan(0);

    for (const call of logged) {
      // The raw carrier object must never be handed to the console sink...
      expect(call[1]).not.toBe(leaky);
      // ...the diagnostic payload is a plain string, not an object carrier...
      expect(typeof call[1]).toBe('string');
      // ...and nothing logged may contain the secret request body.
      expect(JSON.stringify(call[1])).not.toContain(secret);
    }
  });

  it('shows the error state when every shared listing body is malformed', async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => null, // malformed: a null JSON body typed as a listing
    });
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(console, 'error').mockImplementation(() => {});

    render(<ComparisonUrlHandler sharedIds={['x']} />);

    await waitFor(() => expect(screen.getByRole('alert')).toBeInTheDocument());
    expect(addToComparison).not.toHaveBeenCalled();
  });
});

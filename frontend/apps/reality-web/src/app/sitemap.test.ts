import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import sitemap from './sitemap';

// No request scope under Vitest: resolve an empty header set (no tenant host).
vi.mock('next/headers', () => ({ headers: async () => new Headers() }));

const base = process.env.NEXT_PUBLIC_SITE_URL || 'https://www.rlt.sk';
const ID = '11111111-2222-3333-4444-555555555555';

function jsonResponse(body: unknown, ok = true): Response {
  return { ok, status: ok ? 200 : 500, json: async () => body } as unknown as Response;
}

describe('sitemap locale prefixes', () => {
  beforeEach(() => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new Error('api down');
      })
    );
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('serves the default locale (sk) unprefixed and prefixes en', async () => {
    const urls = (await sitemap()).map((entry) => entry.url);
    expect(urls).toContain(`${base}/listings`);
    expect(urls).toContain(`${base}/en/listings`);
    expect(urls).not.toContain(`${base}/sk/listings`);
  });

  it('alternates map sk to the unprefixed URL', async () => {
    const home = (await sitemap())[0];
    const languages = home.alternates?.languages as Record<string, string>;
    expect(languages.sk).toBe(base);
    expect(languages.en).toBe(`${base}/en`);
  });

  it('falls back to the static entries when the listings API fails', async () => {
    const urls = (await sitemap()).map((entry) => entry.url);
    expect(urls.some((url) => url.includes('/listings/'))).toBe(false);
    expect(urls).toContain(`${base}/contact`);
  });
});

describe('sitemap listing detail URLs', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('adds listing detail URLs from the search API, per locale', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse({
        listings: [
          {
            id: ID,
            title: 'Pekný byt',
            slug: `pekn-byt-${ID}`,
            published_at: '2026-01-02T00:00:00Z',
          },
          // No server slug: derived with the listing-wire rule.
          { id: 'abc', title: 'Nice Flat' },
        ],
        total: 2,
        page: 1,
        limit: 100,
      })
    );
    vi.stubGlobal('fetch', fetchMock);

    const entries = await sitemap();
    const urls = entries.map((entry) => entry.url);
    expect(urls).toContain(`${base}/listings/pekn-byt-${ID}`);
    expect(urls).toContain(`${base}/en/listings/pekn-byt-${ID}`);
    expect(urls).toContain(`${base}/listings/nice-flat-abc`);
    // A short page ends the walk: exactly one request.
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const detail = entries.find((entry) => entry.url === `${base}/listings/pekn-byt-${ID}`);
    expect(detail?.lastModified).toEqual(new Date('2026-01-02T00:00:00Z'));
  });

  it('caps the number of pages walked', async () => {
    let n = 0;
    const fetchMock = vi.fn(async () =>
      jsonResponse({
        listings: Array.from({ length: 100 }, () => {
          n += 1;
          return { id: `id-${n}`, title: 'x', slug: `x-id-${n}` };
        }),
        total: 1_000_000,
      })
    );
    vi.stubGlobal('fetch', fetchMock);

    await sitemap();
    expect(fetchMock).toHaveBeenCalledTimes(20);
  });
});

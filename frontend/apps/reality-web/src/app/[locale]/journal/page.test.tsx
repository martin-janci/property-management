/**
 * Journal index — fed by `GET /api/v1/articles`.
 *
 * The page used to render fabricated MOCK_ARTICLES in development and an empty
 * "coming soon" state everywhere else, although reality-server serves a real
 * article list. These tests pin the wiring: real rows are mapped and rendered,
 * an empty or failing feed shows the honest empty state, and the newsletter
 * form stays in its explicit disabled state.
 *
 * next-intl's useTranslations is stubbed to the identity function and
 * useLocale to 'en' by src/test/setup.tsx, so chrome keys render as their own
 * literal and the empty state shows the English copy from `_empty.ts`.
 */

import { render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mapWireArticle } from './_articles';
import { journalEmptyCopy } from './_empty';
import JournalPage from './page';

// Header/Footer pull in the full portal chrome; stub them so this test stays
// focused on the journal body.
vi.mock('@/components/ui', () => ({
  Header: () => <header data-testid="header" />,
  Footer: () => <footer data-testid="footer" />,
}));

function stubFetch(impl: (...args: unknown[]) => Promise<unknown>) {
  const fetchMock = vi.fn(impl);
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
}

function jsonResponse(body: unknown, ok = true) {
  return { ok, status: ok ? 200 : 500, json: async () => body };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('mapWireArticle', () => {
  it('maps the snake_case ArticleSummary wire row', () => {
    expect(
      mapWireArticle({
        id: 'a1',
        slug: 'market-2026',
        title: 'Market 2026',
        excerpt: null,
        category: 'analysis',
        author_name: 'Editorial Team',
        cover_image_url: 'https://cdn.example.com/a.jpg',
        comment_count: 3,
        published_at: '2026-01-02T00:00:00Z',
      })
    ).toEqual({
      id: 'a1',
      slug: 'market-2026',
      title: 'Market 2026',
      excerpt: '',
      category: 'analysis',
      author: 'Editorial Team',
      publishedAt: '2026-01-02T00:00:00Z',
      imageUrl: 'https://cdn.example.com/a.jpg',
    });
  });

  it('drops unsafe cover URLs and rejects rows without id/title', () => {
    expect(
      mapWireArticle({ id: 'a1', title: 'T', cover_image_url: 'javascript:alert(1)' })?.imageUrl
    ).toBeNull();
    expect(mapWireArticle({ id: 'a1' })).toBeNull();
    expect(mapWireArticle(null)).toBeNull();
  });
});

describe('JournalPage', () => {
  it('renders articles returned by GET /api/v1/articles', async () => {
    const fetchMock = stubFetch(async () =>
      jsonResponse({
        articles: [
          { id: 'a1', slug: 'first', title: 'First story', author_name: 'Jane Roe' },
          { id: 'a2', slug: 'second', title: 'Second story', author_name: 'Editorial Team' },
        ],
        total: 2,
        page: 1,
        per_page: 13,
      })
    );

    render(<JournalPage />);

    expect(await screen.findByText('First story')).toBeInTheDocument();
    expect(screen.getByText('Second story')).toBeInTheDocument();
    expect(screen.getByText('Jane Roe')).toBeInTheDocument();
    expect(screen.queryByText(journalEmptyCopy('en').title)).not.toBeInTheDocument();
    expect(String(fetchMock.mock.calls[0]?.[0])).toContain('/api/v1/articles?');
  });

  it('renders the honest coming-soon empty state for an empty feed', async () => {
    stubFetch(async () => jsonResponse({ articles: [], total: 0, page: 1, per_page: 13 }));
    render(<JournalPage />);

    // Locale is mocked to 'en', so the empty state shows the English copy.
    const copy = journalEmptyCopy('en');
    expect(await screen.findByText(copy.title)).toBeInTheDocument();
    expect(screen.getByText(copy.body)).toBeInTheDocument();
  });

  it('falls back to the empty state when the API fails', async () => {
    stubFetch(async () => jsonResponse({}, false));
    render(<JournalPage />);
    expect(await screen.findByText(journalEmptyCopy('en').title)).toBeInTheDocument();
  });

  // Regression: the newsletter form used to fake success (local state only,
  // no API call), silently dropping the address while showing a "subscribed!"
  // message. There is no subscription endpoint yet, so the form must render an
  // explicit, disabled non-functional state instead of pretending the
  // submission worked.
  it('renders the newsletter form in an explicit disabled state, not a fake submit', () => {
    stubFetch(async () => jsonResponse({ articles: [] }));
    render(<JournalPage />);

    expect(screen.getByRole('button', { name: 'newsletterSubmit' })).toBeDisabled();
    expect(screen.getByPlaceholderText('newsletterEmailPlaceholder')).toBeDisabled();
    expect(screen.getByText('newsletterUnavailable')).toBeInTheDocument();
  });
});

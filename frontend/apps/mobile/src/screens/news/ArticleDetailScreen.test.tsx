/**
 * ArticleDetailScreen (UC-13) — state + data-contract characterization tests.
 *
 * The back-button i18n and the App-level navigation wiring are already locked
 * by `DetailBackButton.i18n.test.tsx` and `App.outageNewsDetail.test.tsx`.
 * This suite covers the screen's own render branches and the one invariant the
 * file comment calls out but nothing enforced: a missing `articleId` must NOT
 * fire a `GET /api/v1/news/undefined` request (the query is gated on
 * `enabled: !!articleId`).
 *
 * `useApiQuery` is mocked so the branches can be driven directly, and
 * react-i18next is mocked in `src/test/setup.ts`
 * (`t(key, opts) => opts?.defaultValue ?? key`), so the assertions check for
 * the i18n keys.
 */

import { render, screen } from '@testing-library/react-native';
import { ArticleDetailScreen, articleDetailKey } from './ArticleDetailScreen';

jest.mock('../../hooks/useApi', () => ({
  useApiQuery: jest.fn(),
}));

const mockUseApiQuery = jest.requireMock('../../hooks/useApi').useApiQuery as jest.Mock;

function mockQuery(state: { data?: unknown; isLoading?: boolean; error?: unknown }) {
  mockUseApiQuery.mockReturnValue({
    data: state.data,
    isLoading: state.isLoading ?? false,
    error: state.error ?? null,
  });
}

describe('articleDetailKey', () => {
  it('keys the cache on the article id', () => {
    expect(articleDetailKey('a-42')).toEqual(['news', 'detail', 'a-42']);
  });
});

describe('ArticleDetailScreen', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockQuery({ data: undefined, isLoading: false, error: null });
  });

  describe('missing articleId', () => {
    it('renders the empty state and the back button', async () => {
      await render(<ArticleDetailScreen onBack={jest.fn()} />);
      expect(screen.getByText('news.emptyTitle')).toBeTruthy();
      expect(screen.getByText('news.backToList')).toBeTruthy();
    });

    it('gates the query so no /api/v1/news/undefined request fires', async () => {
      await render(<ArticleDetailScreen onBack={jest.fn()} />);
      expect(mockUseApiQuery).toHaveBeenCalledWith(
        ['news', 'detail', ''],
        expect.any(String),
        expect.objectContaining({ enabled: false })
      );
    });
  });

  describe('with an articleId', () => {
    it('fetches /api/v1/news/{id} with an enabled, id-keyed query', async () => {
      mockQuery({ data: undefined, isLoading: true });
      await render(<ArticleDetailScreen articleId="a-1" onBack={jest.fn()} />);
      expect(mockUseApiQuery).toHaveBeenCalledWith(
        ['news', 'detail', 'a-1'],
        '/api/v1/news/a-1',
        expect.objectContaining({ enabled: true })
      );
    });

    it('shows the loading indicator while fetching', async () => {
      mockQuery({ data: undefined, isLoading: true });
      await render(<ArticleDetailScreen articleId="a-1" onBack={jest.fn()} />);
      expect(screen.getByText('common.loading')).toBeTruthy();
    });

    it('shows the error state when the request fails', async () => {
      mockQuery({ data: undefined, isLoading: false, error: new Error('boom') });
      await render(<ArticleDetailScreen articleId="a-1" onBack={jest.fn()} />);
      expect(screen.getByText('news.loadError')).toBeTruthy();
    });

    it('shows the error state when data is missing even without an error', async () => {
      mockQuery({ data: undefined, isLoading: false, error: null });
      await render(<ArticleDetailScreen articleId="a-1" onBack={jest.fn()} />);
      expect(screen.getByText('news.loadError')).toBeTruthy();
    });

    it('reads the article from the `{ article }` envelope (title, content, cover image)', async () => {
      mockQuery({
        data: {
          article: {
            id: 'a-1',
            title: 'Lift maintenance scheduled',
            content: 'The lift will be out of service on Tuesday.',
            cover_image_url: 'https://example.test/cover.jpg',
            created_at: '2026-01-02T10:00:00Z',
          },
          media: [],
          user_reaction: null,
          reaction_counts: [],
        },
      });
      await render(<ArticleDetailScreen articleId="a-1" onBack={jest.fn()} />);
      expect(screen.getByText('Lift maintenance scheduled')).toBeTruthy();
      expect(screen.getByText('The lift will be out of service on Tuesday.')).toBeTruthy();
      expect(screen.getByTestId('article-cover').props.source).toEqual({
        uri: 'https://example.test/cover.jpg',
      });
    });

    it('falls back to the excerpt when content is empty', async () => {
      mockQuery({
        data: {
          article: {
            id: 'a-2',
            title: 'No body here',
            content: '',
            excerpt: 'Short excerpt stands in for the body.',
            created_at: '2026-01-02T10:00:00Z',
          },
        },
      });
      await render(<ArticleDetailScreen articleId="a-2" onBack={jest.fn()} />);
      expect(screen.getByText('Short excerpt stands in for the body.')).toBeTruthy();
    });

    it('shows the error state for a flat (un-enveloped) body', async () => {
      mockQuery({ data: { id: 'a-3', title: 'Flat', created_at: '2026-01-02T10:00:00Z' } });
      await render(<ArticleDetailScreen articleId="a-3" onBack={jest.fn()} />);
      expect(screen.getByText('news.loadError')).toBeTruthy();
    });

    it('renders without a body when the article is minimal', async () => {
      mockQuery({
        data: {
          article: {
            id: 'a-4',
            title: 'Bare article',
            created_at: '2026-01-02T10:00:00Z',
          },
        },
      });
      await render(<ArticleDetailScreen articleId="a-4" onBack={jest.fn()} />);
      expect(screen.getByText('Bare article')).toBeTruthy();
      // Back button is always present; this confirms the success branch
      // rendered rather than the error/empty branch.
      expect(screen.getByText('news.backToList')).toBeTruthy();
    });
  });
});

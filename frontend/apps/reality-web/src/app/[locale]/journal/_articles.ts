/**
 * Journal feed: reality-server's public `GET /api/v1/articles`
 * (`routes/articles.rs` → `ArticlesListResponse { articles, total, page,
 * per_page }` with snake_case `ArticleSummary` rows).
 */

import { getApiBase } from '@/lib/env';
import { sanitizeHref } from '@/lib/sanitize-url';

export interface JournalArticle {
  id: string;
  slug: string;
  title: string;
  excerpt: string;
  category: string;
  author: string;
  publishedAt: string;
  imageUrl: string | null;
}

/** Newest article is the cover story; the rest fill the "latest" grid. */
const JOURNAL_PAGE_SIZE = 13;

/**
 * Map one `ArticleSummary` wire row to the card model. Returns `null` for a
 * row without the identifying fields so a malformed entry is skipped instead
 * of rendering a blank card.
 */
export function mapWireArticle(row: unknown): JournalArticle | null {
  if (!row || typeof row !== 'object') return null;
  const w = row as Record<string, unknown>;
  if (typeof w.id !== 'string' || typeof w.title !== 'string' || !w.title) return null;
  return {
    id: w.id,
    slug: typeof w.slug === 'string' ? w.slug : w.id,
    title: w.title,
    excerpt: typeof w.excerpt === 'string' ? w.excerpt : '',
    category: typeof w.category === 'string' ? w.category : '',
    author: typeof w.author_name === 'string' ? w.author_name : '',
    publishedAt: typeof w.published_at === 'string' ? w.published_at : '',
    // Only http(s) / relative cover URLs reach the DOM.
    imageUrl: sanitizeHref(typeof w.cover_image_url === 'string' ? w.cover_image_url : null),
  };
}

export async function fetchArticles(signal?: AbortSignal): Promise<JournalArticle[]> {
  const url = `${getApiBase()}/api/v1/articles?page=1&per_page=${JOURNAL_PAGE_SIZE}`;
  const response = await fetch(url, { signal });
  if (!response.ok) throw new Error(`Articles request failed (${response.status})`);
  const body: unknown = await response.json();
  const rows = (body as { articles?: unknown } | null)?.articles;
  if (!Array.isArray(rows)) return [];
  return rows.map(mapWireArticle).filter((a): a is JournalArticle => a !== null);
}

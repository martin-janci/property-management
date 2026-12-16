'use client';

/**
 * Journal / magazine index — Reality Portal.
 * Screen-map: docs/screens/reality/journal.md
 */

import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import { Footer, Header } from '@/components/ui';
import { formatDate } from '@/lib/format';
import { fetchArticles, type JournalArticle } from './_articles';
import { journalEmptyCopy } from './_empty';

// The index is fed by reality-server's public `GET /api/v1/articles` (see
// `_articles.ts`). An empty feed — or an unreachable API — renders the honest
// "coming soon" state from `_empty.ts`; no placeholder articles are ever
// shown. The page chrome (h1, section headings, newsletter form) is localised
// via pages.journal.*.

function ArticleCard({
  article,
  variant = 'default',
}: {
  article: JournalArticle;
  variant?: 'featured' | 'default' | 'compact';
}) {
  const locale = useLocale();
  const isFeatured = variant === 'featured';
  const isCompact = variant === 'compact';
  const published = article.publishedAt
    ? formatDate(article.publishedAt, locale, { dateStyle: 'medium' })
    : '';
  const byline = [article.author, published].filter(Boolean).join(' · ');

  return (
    <article
      style={{
        background: 'var(--ppt-bg-surface)',
        borderRadius: 12,
        overflow: 'hidden',
        boxShadow: '0 1px 4px rgba(0,0,0,.07)',
        display: isCompact ? 'flex' : 'block',
        gap: isCompact ? 16 : 0,
        alignItems: isCompact ? 'center' : 'initial',
      }}
    >
      {!isCompact && article.imageUrl && (
        // eslint-disable-next-line @next/next/no-img-element
        <img
          src={article.imageUrl}
          alt={article.title}
          style={{ width: '100%', height: isFeatured ? 360 : 200, objectFit: 'cover' }}
        />
      )}
      {isCompact && article.imageUrl && (
        // eslint-disable-next-line @next/next/no-img-element
        <img
          src={article.imageUrl}
          alt={article.title}
          style={{ width: 80, height: 80, objectFit: 'cover', borderRadius: 8, flexShrink: 0 }}
        />
      )}
      <div style={{ padding: isCompact ? '8px 0' : 20 }}>
        {article.category && (
          <span
            style={{
              display: 'inline-block',
              fontSize: '0.75rem',
              fontWeight: 600,
              color: 'var(--ppt-color-primary, #2563eb)',
              textTransform: 'uppercase',
              letterSpacing: '.5px',
              marginBottom: 6,
            }}
          >
            {article.category}
          </span>
        )}
        <h3
          style={{
            fontSize: isFeatured ? '1.375rem' : isCompact ? '0.9375rem' : '1.0625rem',
            fontWeight: 700,
            color: 'var(--ppt-fg-primary)',
            margin: '0 0 8px',
            lineHeight: 1.35,
          }}
        >
          {article.title}
        </h3>
        {!isCompact && article.excerpt && (
          <p
            style={{
              fontSize: '0.875rem',
              color: 'var(--ppt-fg-secondary)',
              lineHeight: 1.65,
              margin: '0 0 12px',
            }}
          >
            {article.excerpt}
          </p>
        )}
        {byline && (
          <div style={{ fontSize: '0.8125rem', color: 'var(--ppt-fg-muted, #9ca3af)' }}>
            {byline}
          </div>
        )}
      </div>
    </article>
  );
}

export default function JournalPage() {
  const t = useTranslations('pages.journal');
  const locale = useLocale();

  // `null` while the first request is in flight; an API failure degrades to
  // the empty feed (the "coming soon" state), never to an error wall on a
  // public marketing page.
  const [articles, setArticles] = useState<JournalArticle[] | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    fetchArticles(controller.signal)
      .then(setArticles)
      .catch(() => {
        if (!controller.signal.aborted) setArticles([]);
      });
    return () => controller.abort();
  }, []);

  const isLoading = articles === null;
  const hasArticles = articles !== null && articles.length > 0;
  const emptyCopy = journalEmptyCopy(locale);

  const featured = articles?.[0];
  const latest = articles?.slice(1) ?? [];

  return (
    <div
      data-i18n="pages.journal.root"
      style={{
        minHeight: '100vh',
        display: 'flex',
        flexDirection: 'column',
        background: 'var(--ppt-bg-app)',
      }}
    >
      <Header />

      <main
        style={{
          flex: 1,
          maxWidth: 1200,
          margin: '0 auto',
          padding: '48px 24px',
          width: '100%',
          boxSizing: 'border-box',
        }}
      >
        {/* Page header */}
        <div style={{ marginBottom: 40 }}>
          <h1
            style={{
              fontSize: '2rem',
              fontWeight: 800,
              color: 'var(--ppt-fg-primary)',
              marginBottom: 8,
            }}
          >
            {t('title')}
          </h1>
          <p style={{ color: 'var(--ppt-fg-secondary)' }}>{t('subtitle')}</p>
        </div>

        <div className="journal-grid">
          {/* Main column */}
          <div>
            {/* Honest empty state — shown when the feed has no published
                articles (or the API is unreachable). */}
            {!isLoading && !hasArticles && (
              <section
                style={{
                  background: 'var(--ppt-bg-surface)',
                  border: '1px solid var(--ppt-border-default, #e5e7eb)',
                  borderRadius: 14,
                  padding: '48px 32px',
                  textAlign: 'center',
                  marginBottom: 48,
                }}
              >
                <h2
                  style={{
                    fontSize: '1.375rem',
                    fontWeight: 700,
                    color: 'var(--ppt-fg-primary)',
                    margin: '0 0 8px',
                  }}
                >
                  {emptyCopy.title}
                </h2>
                <p style={{ color: 'var(--ppt-fg-secondary)', margin: 0 }}>{emptyCopy.body}</p>
              </section>
            )}

            {/* Featured */}
            {featured && (
              <section style={{ marginBottom: 48 }}>
                <h2
                  style={{
                    fontSize: '0.875rem',
                    fontWeight: 700,
                    color: 'var(--ppt-fg-muted, #9ca3af)',
                    textTransform: 'uppercase',
                    letterSpacing: '.8px',
                    marginBottom: 16,
                  }}
                >
                  {t('featured')}
                </h2>
                <ArticleCard article={featured} variant="featured" />
              </section>
            )}

            {/* Latest grid */}
            {latest.length > 0 && (
              <section style={{ marginBottom: 48 }}>
                <h2
                  style={{
                    fontSize: '1.25rem',
                    fontWeight: 700,
                    color: 'var(--ppt-fg-primary)',
                    marginBottom: 20,
                  }}
                >
                  {t('latest')}
                </h2>
                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))',
                    gap: 20,
                  }}
                >
                  {latest.map((article) => (
                    <ArticleCard key={article.id} article={article} />
                  ))}
                </div>
              </section>
            )}

            {/* Newsletter */}
            <section
              style={{
                background:
                  'linear-gradient(135deg, var(--ppt-brand-700, #1d4ed8), var(--ppt-brand-500, #3b82f6))',
                borderRadius: 14,
                padding: '36px 32px',
                color: '#fff',
                marginBottom: 48,
              }}
            >
              <h2 style={{ fontSize: '1.375rem', fontWeight: 700, marginBottom: 8 }}>
                {t('newsletterTitle')}
              </h2>
              <p style={{ opacity: 0.85, marginBottom: 20 }}>{t('newsletterIntro')}</p>
              {/* No newsletter subscription endpoint exists yet (screen-map
                  docs/screens/reality/journal.md → endpoints: []). The form
                  previously faked success and silently dropped the address; it
                  is now rendered in an explicit, disabled "not live yet" state
                  so no submission is pretended. Wire the inputs to a real
                  reality-server endpoint and drop `disabled` + the note when the
                  subscription API lands. */}
              <form
                aria-describedby="newsletter-status"
                onSubmit={(e) => e.preventDefault()}
                style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}
              >
                <input
                  type="email"
                  disabled
                  aria-disabled="true"
                  placeholder={t('newsletterEmailPlaceholder')}
                  style={{
                    flex: 1,
                    minWidth: 200,
                    padding: '11px 16px',
                    borderRadius: 8,
                    border: 'none',
                    fontSize: '0.9375rem',
                    outline: 'none',
                    opacity: 0.6,
                    cursor: 'not-allowed',
                  }}
                />
                <button
                  type="submit"
                  disabled
                  aria-disabled="true"
                  style={{
                    padding: '11px 24px',
                    background: '#fff',
                    color: 'var(--ppt-brand-700, #1d4ed8)',
                    border: 'none',
                    borderRadius: 8,
                    fontWeight: 700,
                    cursor: 'not-allowed',
                    whiteSpace: 'nowrap',
                    opacity: 0.6,
                  }}
                >
                  {t('newsletterSubmit')}
                </button>
              </form>
              <p
                id="newsletter-status"
                style={{ opacity: 0.85, marginTop: 12, fontSize: '0.875rem' }}
              >
                {t('newsletterUnavailable')}
              </p>
            </section>
          </div>
        </div>
      </main>

      <Footer />

      <style jsx>{`
        .journal-grid {
          display: grid;
          grid-template-columns: 1fr;
          gap: 40px;
          align-items: start;
        }
      `}</style>
    </div>
  );
}

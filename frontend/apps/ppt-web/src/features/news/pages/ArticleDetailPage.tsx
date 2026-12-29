/**
 * Article Detail Page - Displays a single article with comments and reactions.
 * Epic 59: News & Media Management
 */

import DOMPurify from 'dompurify';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { useAuth } from '../../../contexts';
import { useOrganization } from '../../../hooks';
import { getApiClient } from '../../../lib/api';
import { ArticleComments, ArticleReactions } from '../components';
import type { ArticleCommentWithAuthor, NewsArticle, ReactionCounts, ReactionType } from '../types';

interface ArticleDetailPageProps {
  articleId: string;
}

interface ArticleWithAuthor extends NewsArticle {
  authorName: string;
  authorAvatarUrl: string | null;
}

/** Map a snake_case comment row from the news API to the UI comment type. */
function mapComment(c: Record<string, unknown>, fallbackAuthorName = ''): ArticleCommentWithAuthor {
  return {
    id: c.id as string,
    articleId: c.article_id as string,
    userId: c.user_id as string,
    parentId: (c.parent_id as string | null | undefined) ?? null,
    content: c.content as string,
    isModerated: Boolean(c.is_moderated),
    moderatedAt: (c.moderated_at as string | null | undefined) ?? null,
    moderatedBy: (c.moderated_by as string | null | undefined) ?? null,
    moderationReason: (c.moderation_reason as string | null | undefined) ?? null,
    deletedAt: (c.deleted_at as string | null | undefined) ?? null,
    deletedBy: (c.deleted_by as string | null | undefined) ?? null,
    likeCount: (c.like_count as number | undefined) ?? 0,
    createdAt: c.created_at as string,
    updatedAt: c.updated_at as string,
    // POST /news/{id}/comments returns the bare comment row (no author join),
    // so fall back to the caller-supplied name for freshly created comments.
    authorName: (c.author_name as string | undefined) ?? fallbackAuthorName,
    authorAvatarUrl: (c.author_avatar_url as string | null | undefined) ?? null,
    replyCount: (c.reply_count as number | undefined) ?? 0,
  };
}

export function ArticleDetailPage({ articleId }: ArticleDetailPageProps) {
  const { t, i18n } = useTranslation();
  const { organizationId } = useOrganization();
  const { user } = useAuth();
  const currentUserName =
    [user?.firstName, user?.lastName].filter(Boolean).join(' ') || user?.email || '';
  // Replies are loaded lazily per top-level comment (GET …/comments/{id}/replies).
  const [replies, setReplies] = useState<Record<string, ArticleCommentWithAuthor[]>>({});
  const [article, setArticle] = useState<ArticleWithAuthor | null>(null);
  const [reactionCounts, setReactionCounts] = useState<ReactionCounts | null>(null);
  const [comments, setComments] = useState<ArticleCommentWithAuthor[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [userReaction, setUserReaction] = useState<ReactionType | null>(null);

  const loadArticle = useCallback(async () => {
    if (!organizationId || !articleId) return;

    setLoading(true);
    setError(null);

    try {
      // Route through the shared axios client so every request is authenticated
      // (Bearer token via the request interceptor). Raw `fetch()` here sent no
      // Authorization header and 401'd behind <ProtectedRoute> (#2982). Article
      // load must succeed; reactions/comments stay best-effort, so we use
      // `allSettled` and only surface a failure for the article itself.
      const params = { organization_id: organizationId };
      const client = getApiClient();

      const [articleRes, reactionsRes, commentsRes] = await Promise.allSettled([
        client.get(`/news/${articleId}`, { params }),
        client.get(`/news/${articleId}/reactions/counts`, { params }),
        client.get(`/news/${articleId}/comments`, { params }),
      ]);

      if (articleRes.status === 'rejected') {
        const status = (articleRes.reason as { status?: number } | undefined)?.status;
        setError(status === 404 ? t('errors.articleNotFound') : t('news.errors.loadFailed'));
        return;
      }

      // GET /news/{id} returns `{ article, media, user_reaction, reaction_counts }`
      // (article fields flattened with author_name / author_avatar_url).
      // Tolerate a bare article object as well.
      const articleBody = articleRes.value.data;
      const articleData = articleBody?.article ?? articleBody;

      // Convert snake_case to camelCase
      setArticle({
        id: articleData.id,
        organizationId: articleData.organization_id,
        authorId: articleData.author_id,
        title: articleData.title,
        content: articleData.content,
        excerpt: articleData.excerpt,
        coverImageUrl: articleData.cover_image_url,
        buildingIds: articleData.building_ids || [],
        status: articleData.status,
        publishedAt: articleData.published_at,
        archivedAt: articleData.archived_at,
        pinned: articleData.pinned,
        pinnedAt: articleData.pinned_at,
        pinnedBy: articleData.pinned_by,
        commentsEnabled: articleData.comments_enabled,
        reactionsEnabled: articleData.reactions_enabled,
        viewCount: articleData.view_count,
        reactionCount: articleData.reaction_count,
        commentCount: articleData.comment_count,
        shareCount: articleData.share_count || 0,
        createdAt: articleData.created_at,
        updatedAt: articleData.updated_at,
        authorName: articleData.author_name,
        authorAvatarUrl: articleData.author_avatar_url,
      });

      if (reactionsRes.status === 'fulfilled') {
        setReactionCounts(reactionsRes.value.data);
      } else if (articleBody?.reaction_counts) {
        setReactionCounts(articleBody.reaction_counts);
      }
      if (articleBody?.user_reaction) {
        setUserReaction(articleBody.user_reaction as ReactionType);
      }

      if (commentsRes.status === 'fulfilled') {
        // GET /news/{id}/comments returns `{ comments, count }`; tolerate a bare array.
        const commentsBody = commentsRes.value.data;
        const commentsData = Array.isArray(commentsBody)
          ? commentsBody
          : (commentsBody?.comments ?? []);
        setComments(commentsData.map((c: Record<string, unknown>) => mapComment(c)));
      }

      // Record view (fire and forget)
      client.post(`/news/${articleId}/view`, { organization_id: organizationId }).catch(() => {
        // Silently ignore view tracking errors
      });
    } catch {
      // Any unexpected failure here (a transport error, or a TypeError raised
      // while mapping a malformed/partial 200 response) must surface a
      // translated message — never a raw `err.message`, which ships internal
      // English (e.g. a JS "Cannot read properties of …" string) to every
      // locale. The article-rejection branch above handles 404 vs. generic.
      setError(t('news.errors.loadFailed'));
    } finally {
      setLoading(false);
    }
  }, [organizationId, articleId, t]);

  useEffect(() => {
    loadArticle();
  }, [loadArticle]);

  const handleReaction = useCallback(
    async (reactionType: ReactionType) => {
      if (!organizationId || !articleId) return;

      try {
        const response = await getApiClient().post(`/news/${articleId}/reactions`, {
          organization_id: organizationId,
          // The server's ToggleReactionRequest field is `reaction`; sending
          // `reaction_type` failed deserialization (422) on every click.
          reaction: reactionType,
        });

        const result = response.data;
        setUserReaction(result.added ? reactionType : null);

        // The toggle response already carries the fresh counts; only fall back
        // to a separate read if an older server omits them.
        if (result.reaction_counts) {
          setReactionCounts(result.reaction_counts);
        } else {
          const countsRes = await getApiClient().get(`/news/${articleId}/reactions/counts`, {
            params: { organization_id: organizationId },
          });
          setReactionCounts(countsRes.data);
        }
      } catch (err) {
        setError(err instanceof Error ? err.message : t('news.errors.reactionFailed'));
      }
    },
    [organizationId, articleId, t]
  );

  const handleAddComment = useCallback(
    async (content: string, parentId?: string) => {
      if (!organizationId || !articleId) return;

      try {
        const response = await getApiClient().post(`/news/${articleId}/comments`, {
          organization_id: organizationId,
          content,
          parent_id: parentId,
        });

        const newComment = mapComment(response.data, currentUserName);
        if (parentId) {
          // A reply belongs under its parent, not in the top-level list (the
          // list endpoint only returns top-level comments, so it would vanish
          // on reload). Show it in the parent's thread and bump the counter.
          setReplies((prev) => ({ ...prev, [parentId]: [...(prev[parentId] ?? []), newComment] }));
          setComments((prev) =>
            prev.map((c) => (c.id === parentId ? { ...c, replyCount: c.replyCount + 1 } : c))
          );
        } else {
          setComments((prev) => [...prev, newComment]);
        }
      } catch (err) {
        setError(err instanceof Error ? err.message : t('news.errors.commentPostFailed'));
      }
    },
    [organizationId, articleId, currentUserName, t]
  );

  const handleLoadReplies = useCallback(
    async (commentId: string) => {
      if (!organizationId || !articleId) return;

      try {
        const response = await getApiClient().get(
          `/news/${articleId}/comments/${commentId}/replies`,
          { params: { organization_id: organizationId } }
        );
        // Same `{ comments, count }` envelope as the top-level list.
        const body = response.data;
        const rows = Array.isArray(body) ? body : (body?.comments ?? []);
        setReplies((prev) => ({
          ...prev,
          [commentId]: rows.map((c: Record<string, unknown>) => mapComment(c)),
        }));
      } catch (err) {
        setError(err instanceof Error ? err.message : t('news.errors.loadFailed'));
      }
    },
    [organizationId, articleId, t]
  );

  const handleEditComment = useCallback(
    async (commentId: string, content: string) => {
      if (!organizationId || !articleId) return;

      try {
        const response = await getApiClient().put(`/news/${articleId}/comments/${commentId}`, {
          organization_id: organizationId,
          content,
        });

        const updatedData = response.data;
        const applyEdit = (c: ArticleCommentWithAuthor): ArticleCommentWithAuthor =>
          c.id === commentId
            ? { ...c, content: updatedData.content, updatedAt: updatedData.updated_at }
            : c;
        setComments((prev) => prev.map(applyEdit));
        setReplies((prev) =>
          Object.fromEntries(Object.entries(prev).map(([id, list]) => [id, list.map(applyEdit)]))
        );
      } catch (err) {
        setError(err instanceof Error ? err.message : t('news.errors.commentUpdateFailed'));
      }
    },
    [organizationId, articleId, t]
  );

  const handleDeleteComment = useCallback(
    async (commentId: string) => {
      if (!organizationId || !articleId) return;

      try {
        await getApiClient().delete(`/news/${articleId}/comments/${commentId}`, {
          params: { organization_id: organizationId },
        });

        setComments((prev) => prev.filter((c) => c.id !== commentId));
        setReplies((prev) =>
          Object.fromEntries(
            Object.entries(prev).map(([id, list]) => [id, list.filter((c) => c.id !== commentId)])
          )
        );
      } catch (err) {
        setError(err instanceof Error ? err.message : t('news.errors.commentDeleteFailed'));
      }
    },
    [organizationId, articleId, t]
  );

  if (!organizationId) {
    return <div className="article-error">{t('common.selectOrganization')}</div>;
  }

  if (loading) {
    return <div className="article-loading">{t('news.loadingArticle')}</div>;
  }

  if (error) {
    return (
      <div className="article-error" role="alert">
        {error}
        <button type="button" onClick={loadArticle}>
          {t('common.retry')}
        </button>
      </div>
    );
  }

  if (!article) {
    return <div className="article-not-found">{t('errors.articleNotFound')}</div>;
  }

  return (
    <article className="article-detail-page">
      <header className="article-header">
        <Link to="/news" className="back-link">
          &larr; {t('news.backToNews')}
        </Link>

        {article.pinned && <span className="pinned-badge">{t('news.pinned')}</span>}

        <h1>{article.title}</h1>

        <div className="article-meta">
          <span className="author">
            {article.authorAvatarUrl && (
              <img
                src={article.authorAvatarUrl}
                alt={article.authorName}
                className="author-avatar"
              />
            )}
            {article.authorName}
          </span>
          {article.publishedAt && (
            <time dateTime={article.publishedAt}>
              {new Date(article.publishedAt).toLocaleDateString(i18n.language)}
            </time>
          )}
          <span className="views">{t('news.viewCount', { count: article.viewCount })}</span>
        </div>
      </header>

      {article.coverImageUrl && (
        <img src={article.coverImageUrl} alt={article.title} className="article-cover-image" />
      )}

      <div
        className="article-content"
        // biome-ignore lint/security/noDangerouslySetInnerHtml: Content is sanitized with an explicit allowlist (defense-in-depth)
        dangerouslySetInnerHTML={{
          __html: DOMPurify.sanitize(article.content, {
            ALLOWED_TAGS: [
              'a',
              'b',
              'blockquote',
              'br',
              'code',
              'em',
              'figure',
              'figcaption',
              'h2',
              'h3',
              'h4',
              'hr',
              'i',
              'img',
              'li',
              'ol',
              'p',
              'pre',
              'strong',
              'ul',
            ],
            ALLOWED_ATTR: ['href', 'title', 'alt', 'src'],
            ALLOWED_URI_REGEXP: /^(?:(?:https?|mailto):|[^a-z]|[a-z+.-]+(?:[^a-z+.\-:]|$))/i,
          }),
        }}
      />

      {article.reactionsEnabled && reactionCounts && (
        <section className="article-reactions-section" aria-label={t('aria.reactions')}>
          <ArticleReactions
            reactionCounts={reactionCounts}
            userReaction={userReaction}
            onToggleReaction={handleReaction}
          />
        </section>
      )}

      {article.commentsEnabled && (
        <section className="article-comments-section" aria-label={t('aria.comments')}>
          <ArticleComments
            comments={comments}
            onAddComment={handleAddComment}
            onEditComment={handleEditComment}
            onDeleteComment={handleDeleteComment}
            onLoadReplies={handleLoadReplies}
            replies={replies}
            currentUserId={user?.id}
          />
        </section>
      )}
    </article>
  );
}

export default ArticleDetailPage;

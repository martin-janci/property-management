/**
 * ArticleDetailScreen (UC-13).
 *
 * Full view for a single news article. Reached from `NewsScreen` when a card
 * is tapped — `onNavigate('ArticleDetail', { articleId })`. Before this screen
 * existed the tap fell through the `App.tsx` switch default and bounced the
 * user back to the Dashboard with the `articleId` param discarded.
 *
 * Loads `GET /api/v1/news/{id}` for the article body. The id is optional at
 * the prop boundary (App hands it from untyped navigation params); a missing
 * id renders a back-only empty state rather than firing a `/news/undefined`
 * request — the query is gated on `enabled: !!articleId`.
 */

import { useTranslation } from 'react-i18next';
import {
  ActivityIndicator,
  Image,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import { useApiQuery } from '../../hooks/useApi';
import { formatDate } from '../../i18n/format';
import { colors, screenStyles as s } from '../shared/screenStyles';

/**
 * Wire shape of `GET /api/v1/news/{id}` — the api-server's
 * `ArticleDetailResponse { article, media, user_reaction, reaction_counts }`.
 * `article` is `ArticleWithDetails`, which flattens a `NewsArticle` (body in
 * `content`, image in `cover_image_url`). The server sends no category.
 */
interface ApiNewsArticle {
  id: string;
  title: string;
  content?: string | null;
  excerpt?: string | null;
  cover_image_url?: string | null;
  published_at?: string | null;
  created_at: string;
}

interface ApiArticleDetailResponse {
  article: ApiNewsArticle;
  media?: unknown[];
  user_reaction?: string | null;
  reaction_counts?: unknown;
}

export const articleDetailKey = (id: string) => ['news', 'detail', id] as const;

interface ArticleDetailScreenProps {
  articleId?: string;
  onBack?: () => void;
}

export function ArticleDetailScreen({ articleId, onBack }: ArticleDetailScreenProps) {
  const { t } = useTranslation();

  const { data, isLoading, error } = useApiQuery<ApiArticleDetailResponse>(
    articleDetailKey(articleId ?? ''),
    `/api/v1/news/${articleId}`,
    { staleTime: 60_000, enabled: !!articleId }
  );

  const back = (
    <Pressable style={styles.backButton} onPress={onBack} disabled={!onBack}>
      <Text style={styles.backButtonText}>{t('news.backToList')}</Text>
    </Pressable>
  );

  // `articleId` is missing only if navigation was wired up wrong — render a
  // back-only empty state instead of fetching `/news/undefined`.
  if (!articleId) {
    return (
      <View style={s.container}>
        {back}
        <View style={s.emptyState}>
          <Text style={s.emptyTitle}>{t('news.emptyTitle')}</Text>
        </View>
      </View>
    );
  }

  if (isLoading) {
    return (
      <View style={s.container}>
        {back}
        <View style={s.emptyState}>
          <ActivityIndicator size="large" color={colors.accent} />
          <Text style={s.emptyText}>{t('common.loading')}</Text>
        </View>
      </View>
    );
  }

  if (error || !data?.article) {
    return (
      <View style={s.container}>
        {back}
        <View style={s.emptyState}>
          <Text style={s.emptyIcon}>⚠️</Text>
          <Text style={s.emptyTitle}>{t('news.loadError')}</Text>
        </View>
      </View>
    );
  }

  const article = data.article;
  const body = article.content || article.excerpt || '';

  return (
    <View style={s.container}>
      {back}
      <ScrollView style={s.scrollView}>
        <View style={s.card}>
          {article.cover_image_url ? (
            <Image
              testID="article-cover"
              source={{ uri: article.cover_image_url }}
              style={styles.cover}
            />
          ) : null}
          <View style={s.cardHeader}>
            <Text style={s.cardTitle} numberOfLines={3}>
              {article.title}
            </Text>
          </View>
          <Text style={[s.cardMeta, { marginBottom: 8 }]}>
            {formatDate(article.published_at ?? article.created_at)}
          </Text>
          {body ? <Text style={s.cardBody}>{body}</Text> : null}
        </View>
        <View style={s.bottomSpacer} />
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  backButton: {
    paddingHorizontal: 20,
    paddingTop: 56,
    paddingBottom: 12,
    backgroundColor: colors.surface,
    borderBottomWidth: 1,
    borderBottomColor: colors.border,
  },
  backButtonText: {
    fontSize: 15,
    color: colors.accent,
    fontWeight: '500',
  },
  cover: { width: '100%', height: 160, borderRadius: 8, marginBottom: 12 },
});

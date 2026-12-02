/**
 * OutageDetailScreen (UC-12).
 *
 * Full view for a single utility outage. Reached from `OutagesScreen` when a
 * card is tapped — `onNavigate('OutageDetail', { outageId })`. Before this
 * screen existed the tap fell through the `App.tsx` switch default and bounced
 * the user back to the Dashboard with the `outageId` param discarded.
 *
 * Loads `GET /api/v1/outages/{id}` for the detail body. The id is optional at
 * the prop boundary (App hands it from untyped navigation params); a missing
 * id renders a back-only empty state rather than firing a `/outages/undefined`
 * request — the query is gated on `enabled: !!outageId`.
 */

import { useTranslation } from 'react-i18next';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useApiQuery } from '../../hooks/useApi';
import { colors, screenStyles as s } from '../shared/screenStyles';
import { type ApiOutage, formatRange, toUiOutage } from './OutagesScreen';

/**
 * `GET /api/v1/outages/{id}` returns `OutageDetailResponse { outage }`, where
 * `outage` is `OutageWithDetails` (a flattened `Outage` plus creator/read info).
 */
interface ApiOutageDetailResponse {
  outage: ApiOutage;
}

export const outageDetailKey = (id: string) => ['outages', 'detail', id] as const;

interface OutageDetailScreenProps {
  outageId?: string;
  onBack?: () => void;
}

export function OutageDetailScreen({ outageId, onBack }: OutageDetailScreenProps) {
  const { t } = useTranslation();

  const { data, isLoading, error } = useApiQuery<ApiOutageDetailResponse>(
    outageDetailKey(outageId ?? ''),
    `/api/v1/outages/${outageId}`,
    { staleTime: 30_000, enabled: !!outageId }
  );

  const back = (
    <Pressable style={styles.backButton} onPress={onBack} disabled={!onBack}>
      <Text style={styles.backButtonText}>{t('outages.backToList')}</Text>
    </Pressable>
  );

  // `outageId` is missing only if navigation was wired up wrong — render a
  // back-only empty state instead of fetching `/outages/undefined`.
  if (!outageId) {
    return (
      <View style={s.container}>
        {back}
        <View style={s.emptyState}>
          <Text style={s.emptyTitle}>{t('outages.emptyTitle')}</Text>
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

  if (error || !data?.outage) {
    return (
      <View style={s.container}>
        {back}
        <View style={s.emptyState}>
          <Text style={s.emptyIcon}>⚠️</Text>
          <Text style={s.emptyTitle}>{t('outages.loadError')}</Text>
        </View>
      </View>
    );
  }

  const outage = toUiOutage(data.outage);

  return (
    <View style={s.container}>
      {back}
      <ScrollView style={s.scrollView}>
        <View style={s.card}>
          <Text style={s.cardTitle}>{outage.title}</Text>
          <View style={s.cardFooter}>
            <Text style={s.cardMeta}>{formatRange(outage.startsAt, outage.endsAt)}</Text>
            <View style={s.badge}>
              <Text style={s.badgeText}>{t(`outages.status.${outage.status}`)}</Text>
            </View>
          </View>
          {outage.description ? <Text style={s.cardBody}>{outage.description}</Text> : null}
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
});

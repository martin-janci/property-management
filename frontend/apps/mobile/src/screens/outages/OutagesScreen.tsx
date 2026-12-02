/**
 * OutagesScreen (UC-12).
 *
 * Lists planned and active utility outages affecting the building.
 */

import { useCallback, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pressable, RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useApiQuery } from '../../hooks/useApi';
import { formatDate, formatTime } from '../../i18n/format';
import { colors, screenStyles as s } from '../shared/screenStyles';

export type OutageCommodity = 'water' | 'electricity' | 'gas' | 'heating' | 'internet' | 'other';
export type OutageStatus = 'scheduled' | 'in_progress' | 'resolved' | 'cancelled';
export type OutageSeverity = 'low' | 'medium' | 'high' | 'critical';

export interface Outage {
  id: string;
  commodity: OutageCommodity;
  title: string;
  description: string;
  status: OutageStatus;
  severity: OutageSeverity;
  startsAt: string;
  /** `null` for an open-ended outage (no scheduled/actual end yet). */
  endsAt: string | null;
}

/**
 * Wire shape of the api-server `OutageSummary` (list) and the flattened
 * `Outage` inside `OutageWithDetails` (detail). Field names are snake_case
 * (no serde rename on the server). `description` is only present on detail.
 */
export interface ApiOutage {
  id: string;
  commodity: string;
  title: string;
  description?: string | null;
  status: string;
  severity?: string | null;
  scheduled_start: string;
  scheduled_end?: string | null;
  actual_start?: string | null;
  actual_end?: string | null;
}

interface ApiOutageListResponse {
  outages: ApiOutage[];
  count?: number;
  total?: number;
}

const OUTAGE_COMMODITIES: readonly OutageCommodity[] = [
  'water',
  'electricity',
  'gas',
  'heating',
  'internet',
  'other',
];
const OUTAGE_SEVERITIES: readonly OutageSeverity[] = ['low', 'medium', 'high', 'critical'];

/**
 * Server status vocabulary (`outage_status` in backend/crates/db/src/models/outage.rs)
 * -> UI status. Unknown values fall back to 'scheduled'.
 */
const SERVER_STATUS_TO_UI: Readonly<Record<string, OutageStatus>> = {
  planned: 'scheduled',
  ongoing: 'in_progress',
  resolved: 'resolved',
  cancelled: 'cancelled',
};

export function toUiStatus(status: string | null | undefined): OutageStatus {
  return (status && SERVER_STATUS_TO_UI[status]) || 'scheduled';
}

// `as Foo ?? default` doesn't actually guard at runtime — an unknown value
// flows through and then blows up `commodityIcon` / `severityColor` /
// `statusBadgeColor`. Narrow against the allow-list instead.
export const narrow = <T extends string>(
  value: string | null | undefined,
  allowed: readonly T[],
  fallback: T
): T => (value && (allowed as readonly string[]).includes(value) ? (value as T) : fallback);

export function toUiOutage(o: ApiOutage): Outage {
  return {
    id: o.id,
    commodity: narrow(o.commodity, OUTAGE_COMMODITIES, 'other'),
    title: o.title,
    description: o.description ?? '',
    status: toUiStatus(o.status),
    severity: narrow(o.severity, OUTAGE_SEVERITIES, 'low'),
    startsAt: o.actual_start ?? o.scheduled_start,
    endsAt: o.actual_end ?? o.scheduled_end ?? null,
  };
}

function commodityIcon(commodity: OutageCommodity): string {
  switch (commodity) {
    case 'water':
      return '💧';
    case 'electricity':
      return '⚡';
    case 'gas':
      return '🟦';
    case 'heating':
      return '🌡️';
    case 'internet':
      return '🛰️';
    case 'other':
      return '⚠️';
  }
}

function severityColor(severity: OutageSeverity): string {
  return severity === 'high' || severity === 'critical'
    ? colors.danger
    : severity === 'medium'
      ? colors.warning
      : colors.success;
}

export function formatRange(startsAt: string, endsAt: string | null | undefined): string {
  const start = new Date(startsAt);
  const dateOpts: Intl.DateTimeFormatOptions = { month: 'short', day: 'numeric' };
  const timeOpts: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
  // Open-ended outage (no scheduled end yet): show the start only.
  if (!endsAt) {
    return `${formatDate(start, dateOpts)} · ${formatTime(start, timeOpts)} – …`;
  }
  const end = new Date(endsAt);
  const sameDay = start.toDateString() === end.toDateString();
  if (sameDay) {
    return `${formatDate(start, dateOpts)} · ${formatTime(start, timeOpts)} – ${formatTime(
      end,
      timeOpts
    )}`;
  }
  return `${formatDate(start, dateOpts)} – ${formatDate(end, dateOpts)}`;
}

interface OutagesScreenProps {
  onNavigate?: (screen: string, params?: Record<string, unknown>) => void;
}

export function OutagesScreen({ onNavigate }: OutagesScreenProps) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<'all' | OutageStatus>('all');

  const { data, isLoading, error, refetch, isFetching } = useApiQuery<ApiOutageListResponse>(
    ['outages', 'list'],
    '/api/v1/outages',
    { staleTime: 30_000 }
  );

  const outages: Outage[] = (data?.outages ?? []).map(toUiOutage);

  const onRefresh = useCallback(async () => {
    await refetch();
  }, [refetch]);

  const filtered = useMemo(
    () => (filter === 'all' ? outages : outages.filter((o) => o.status === filter)),
    [outages, filter]
  );

  const filters: ReadonlyArray<{ value: 'all' | OutageStatus; label: string }> = [
    { value: 'all', label: t('outages.filters.all') },
    { value: 'scheduled', label: t('outages.filters.scheduled') },
    { value: 'in_progress', label: t('outages.filters.active') },
    { value: 'resolved', label: t('outages.filters.resolved') },
  ];

  return (
    <View style={s.container}>
      <View style={s.header}>
        <Text style={s.headerTitle}>{t('outages.title')}</Text>
        <Text style={s.headerSubtitle}>{t('outages.subtitle')}</Text>
      </View>

      <View style={s.filtersWrapper}>
        <ScrollView horizontal showsHorizontalScrollIndicator={false}>
          <View style={s.filtersRow}>
            {filters.map((option) => (
              <Pressable
                key={option.value}
                style={[s.filterChip, filter === option.value && s.filterChipActive]}
                onPress={() => setFilter(option.value)}
              >
                <Text style={[s.filterText, filter === option.value && s.filterTextActive]}>
                  {option.label}
                </Text>
              </Pressable>
            ))}
          </View>
        </ScrollView>
      </View>

      <ScrollView
        style={s.scrollView}
        refreshControl={<RefreshControl refreshing={isFetching} onRefresh={onRefresh} />}
      >
        {isLoading ? (
          <View style={s.emptyState}>
            <Text style={s.emptyTitle}>{t('common.loading')}</Text>
          </View>
        ) : error ? (
          <View style={s.emptyState}>
            <Text style={s.emptyIcon}>⚠️</Text>
            <Text style={s.emptyTitle}>{t('outages.loadError')}</Text>
          </View>
        ) : filtered.length === 0 ? (
          <View style={s.emptyState}>
            <Text style={s.emptyIcon}>✅</Text>
            <Text style={s.emptyTitle}>{t('outages.emptyTitle')}</Text>
            <Text style={s.emptyText}>{t('outages.emptyText')}</Text>
          </View>
        ) : (
          filtered.map((outage) => (
            <Pressable
              key={outage.id}
              style={s.card}
              onPress={() => onNavigate?.('OutageDetail', { outageId: outage.id })}
            >
              <View style={s.cardHeader}>
                <Text style={styles.icon}>{commodityIcon(outage.commodity)}</Text>
                <Text style={[s.cardTitle, { marginLeft: 8 }]} numberOfLines={2}>
                  {outage.title}
                </Text>
                <View style={[styles.dot, { backgroundColor: severityColor(outage.severity) }]} />
              </View>
              <Text style={s.cardBody}>{outage.description}</Text>
              <View style={s.cardFooter}>
                <Text style={s.cardMeta}>{formatRange(outage.startsAt, outage.endsAt)}</Text>
                <View style={s.badge}>
                  <Text style={s.badgeText}>{t(`outages.status.${outage.status}`)}</Text>
                </View>
              </View>
            </Pressable>
          ))
        )}
        <View style={s.bottomSpacer} />
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  icon: { fontSize: 20 },
  dot: { width: 12, height: 12, borderRadius: 6, marginLeft: 8 },
});

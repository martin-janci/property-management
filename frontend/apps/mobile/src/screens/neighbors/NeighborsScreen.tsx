/**
 * NeighborsScreen (UC-06).
 *
 * Lists fellow residents who have opted into the directory.
 * Wired to backend GET /api/v1/buildings/{building_id}/neighbors
 * with privacy-aware filtering (Epic 6, Story 6.6).
 *
 * Building context: fetches the first building the user belongs to
 * from GET /api/v1/buildings; consistent with other mobile screens.
 */

import { useCallback, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ActivityIndicator,
  Pressable,
  RefreshControl,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import { useApiQuery, useTenantId } from '../../hooks/useApi';
import { colors, screenStyles as s } from '../shared/screenStyles';

// ---------------------------------------------------------------------------
// Types (mirrors backend NeighborView / PrivacySettings)
// ---------------------------------------------------------------------------

export interface NeighborView {
  user_id: string;
  display_name: string;
  unit_label: string;
  is_visible: boolean;
  email: string | null;
  phone: string | null;
  resident_type: string;
}

export interface NeighborsResponse {
  neighbors: NeighborView[];
  count: number;
  total: number;
}

export interface BuildingItem {
  id: string;
  name?: string | null;
}

/** Response shape of `GET /api/v1/buildings` (`BuildingsListResponse`). */
export interface BuildingsPaginatedResponse {
  buildings: BuildingItem[];
  total: number;
}

/**
 * Resolve the first building from the `GET /api/v1/buildings` response.
 *
 * The backend returns `{ buildings, total }` — NOT the legacy `{ items }`
 * shape the screen used to read, which always yielded `undefined` and broke
 * the neighbours lookup. Returns id/name (name coerced from a nullable
 * string to `undefined`) or both `undefined` when the list is empty/absent.
 */
export function selectBuilding(data: BuildingsPaginatedResponse | undefined): {
  buildingId: string | undefined;
  buildingName: string | undefined;
} {
  const first = data?.buildings?.[0];
  return {
    buildingId: first?.id,
    buildingName: first?.name ?? undefined,
  };
}

/**
 * Resolve the building whose neighbours the resident may see.
 *
 * `GET /api/v1/buildings/{id}/neighbors` answers with an EMPTY list unless the
 * caller lives in that building, and `GET /api/v1/buildings` lists every
 * building of the organization (newest first). Taking the first one therefore
 * left the directory — and the "new message" recipient list — empty for every
 * resident whose building is not the organization's newest. The caller's own
 * units (`GET /api/v1/users/me/units`, camelCase `MyUnit[]`) name the right
 * building; an active association wins over an ended one. The organization's
 * first building is only a fallback for callers without a unit.
 */
export function selectOwnBuilding(
  myUnits: unknown,
  buildings: BuildingsPaginatedResponse | undefined
): {
  buildingId: string | undefined;
  buildingName: string | undefined;
} {
  const rows = Array.isArray(myUnits) ? myUnits : [];
  let own: { id: string; name: string | undefined } | undefined;
  for (const row of rows) {
    const r = row as {
      association?: { isActive?: unknown };
      unit?: { buildingId?: unknown };
      building?: { id?: unknown; name?: unknown };
    } | null;
    const id =
      typeof r?.unit?.buildingId === 'string' && r.unit.buildingId
        ? r.unit.buildingId
        : typeof r?.building?.id === 'string' && r.building.id
          ? r.building.id
          : undefined;
    if (!id) continue;
    const name = typeof r?.building?.name === 'string' ? r.building.name : undefined;
    if (r?.association?.isActive !== false) {
      own = { id, name };
      break;
    }
    own ??= { id, name };
  }
  if (own) return { buildingId: own.id, buildingName: own.name || undefined };
  return selectBuilding(buildings);
}

/** Query key + path of the caller's own units (shared with PersonMonthsScreen). */
export const MY_UNITS_QUERY_KEY = ['my-units', 'list'] as const;
export const MY_UNITS_PATH = '/api/v1/users/me/units';

/**
 * Privacy-aware filter: keeps only neighbours whose `is_visible` flag is
 * true (i.e. residents who have opted into the directory).
 *
 * Exported for unit-testing (Coverage 6-6).
 */
export function filterVisible(neighbors: NeighborView[]): NeighborView[] {
  return neighbors.filter((n) => n.is_visible);
}

/**
 * Search filter: narrows the visible list by display_name or unit_label.
 * An empty / whitespace-only query returns the full list unchanged.
 *
 * Exported for unit-testing (Coverage 6-6).
 */
export function filterBySearch(neighbors: NeighborView[], search: string): NeighborView[] {
  const q = search.trim().toLowerCase();
  if (q === '') return neighbors;
  return neighbors.filter((n) => `${n.display_name} ${n.unit_label}`.toLowerCase().includes(q));
}

/**
 * Derive the two-character avatar initials from a display name.
 * "Alice Smith" → "AS", "Bob" → "BO", "" → "".
 *
 * Exported for unit-testing (Coverage 6-6).
 */
export function getInitials(name: string): string {
  return name
    .split(' ')
    .map((w) => w[0] ?? '')
    .join('')
    .toUpperCase()
    .slice(0, 2);
}

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

interface NeighborsScreenProps {
  onNavigate?: (screen: string, params?: Record<string, unknown>) => void;
}

export function NeighborsScreen(_props: NeighborsScreenProps) {
  const { t } = useTranslation();
  const [search, setSearch] = useState('');
  const [refreshKey, setRefreshKey] = useState(0);

  // Fetch the first building the user belongs to
  // `organization_id` is a required query param of `GET /api/v1/buildings`
  // (400 without it); same key + path as BuildingsScreen so the two share a cache.
  const { tenantId } = useTenantId();
  const buildingsQuery = useApiQuery<BuildingsPaginatedResponse>(
    ['buildings', 'list', tenantId],
    `/api/v1/buildings?organization_id=${tenantId ?? ''}`,
    { enabled: !!tenantId }
  );

  // The neighbours endpoint only answers for a building the caller lives in,
  // so resolve it from the caller's own units (see `selectOwnBuilding`).
  const unitsQuery = useApiQuery<unknown>(MY_UNITS_QUERY_KEY, MY_UNITS_PATH, {
    staleTime: 60_000,
  });
  const { buildingId, buildingName } = unitsQuery.isLoading
    ? { buildingId: undefined, buildingName: undefined }
    : selectOwnBuilding(unitsQuery.data, buildingsQuery.data);

  // Fetch neighbors once we have a building id
  const neighborsQuery = useApiQuery<NeighborsResponse>(
    ['neighbors', 'list', buildingId ?? '', refreshKey],
    `/api/v1/buildings/${buildingId}/neighbors`,
    { enabled: !!buildingId }
  );

  const isLoading = unitsQuery.isLoading || buildingsQuery.isLoading || neighborsQuery.isLoading;
  const error = buildingsQuery.error ?? neighborsQuery.error;

  const onRefresh = useCallback(() => {
    setRefreshKey((k) => k + 1);
  }, []);

  // Only show visible neighbors (privacy-aware filtering)
  const visibleNeighbors = useMemo(
    () => filterVisible(neighborsQuery.data?.neighbors ?? []),
    [neighborsQuery.data]
  );

  const filtered = useMemo(
    () => filterBySearch(visibleNeighbors, search),
    [visibleNeighbors, search]
  );

  if (isLoading) {
    return (
      <View style={[s.container, styles.center]}>
        <ActivityIndicator size="large" color={colors.accent} />
        <Text style={[s.cardMeta, { marginTop: 12 }]}>{t('neighbors.loading')}</Text>
      </View>
    );
  }

  if (error) {
    return (
      <View style={[s.container, styles.center]}>
        <Text style={s.emptyIcon}>⚠️</Text>
        <Text style={s.emptyTitle}>{t('neighbors.loadError')}</Text>
        <Pressable style={[s.primaryButton, { marginTop: 16 }]} onPress={onRefresh}>
          <Text style={s.primaryButtonText}>{t('common.retry')}</Text>
        </Pressable>
      </View>
    );
  }

  return (
    <View style={s.container}>
      <View style={s.header}>
        <Text style={s.headerTitle}>{t('neighbors.title')}</Text>
        <Text style={s.headerSubtitle}>
          {buildingName
            ? t('neighbors.subtitle', {
                count: visibleNeighbors.length,
                building: buildingName,
              })
            : t('neighbors.subtitleGeneric', { count: visibleNeighbors.length })}
        </Text>
      </View>

      <View style={s.searchContainer}>
        <TextInput
          style={s.searchInput}
          placeholder={t('neighbors.searchPlaceholder')}
          value={search}
          onChangeText={setSearch}
        />
      </View>

      <ScrollView
        style={s.scrollView}
        refreshControl={
          <RefreshControl
            refreshing={neighborsQuery.isFetching && !isLoading}
            onRefresh={onRefresh}
          />
        }
      >
        {filtered.length === 0 ? (
          <View style={s.emptyState}>
            <Text style={s.emptyIcon}>🏘️</Text>
            <Text style={s.emptyTitle}>
              {search.trim() ? t('neighbors.noMatches') : t('neighbors.emptyTitle')}
            </Text>
            <Text style={s.emptyText}>
              {search.trim() ? t('neighbors.noMatchesText') : t('neighbors.emptyText')}
            </Text>
          </View>
        ) : (
          // The list row shows the full neighbour record (name, unit, phone,
          // email). There is no NeighborDetail screen, so the row is a static
          // card rather than a dead navigation target.
          filtered.map((neighbor) => (
            <View key={neighbor.user_id} style={[s.card, styles.row]}>
              <View style={styles.avatar}>
                <Text style={styles.avatarText}>{getInitials(neighbor.display_name)}</Text>
              </View>
              <View style={styles.info}>
                <Text style={s.cardTitle}>{neighbor.display_name}</Text>
                <Text style={s.cardMeta}>
                  {neighbor.unit_label}
                  {neighbor.resident_type === 'owner' ? ` · ${t('neighbors.owner')}` : ''}
                </Text>
                {neighbor.phone && <Text style={styles.contact}>📞 {neighbor.phone}</Text>}
                {neighbor.email && <Text style={styles.contact}>✉️ {neighbor.email}</Text>}
              </View>
            </View>
          ))
        )}

        <View style={s.bottomSpacer} />
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  center: { alignItems: 'center', justifyContent: 'center' },
  row: { flexDirection: 'row', alignItems: 'center', gap: 16 },
  avatar: {
    width: 56,
    height: 56,
    borderRadius: 28,
    backgroundColor: colors.accent,
    alignItems: 'center',
    justifyContent: 'center',
  },
  avatarText: { color: colors.surface, fontSize: 18, fontWeight: '600' },
  info: { flex: 1 },
  contact: { fontSize: 13, color: colors.textMuted, marginTop: 4 },
});

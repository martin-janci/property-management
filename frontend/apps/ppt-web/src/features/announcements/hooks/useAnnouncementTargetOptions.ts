/**
 * Options for the announcement target selector (UC-06).
 *
 * The create/edit announcement pages used to pass empty `buildings`, `units`
 * and `roles` lists, so only "All users" could ever be targeted. This hook
 * loads the real choices:
 *
 * - buildings: `GET /api/v1/buildings` (first 100, the server's max page)
 * - units: `GET /api/v1/buildings/{id}/units` for each of those buildings,
 *   every page, fetched only while the "units" target is selected
 * - roles: the org membership roles (`user_memberships.role` keys); the
 *   server takes them in `target_roles` and matches members by role
 */

import type { AnnouncementTargetType, UnitSummary } from '@ppt/api-client';
import { listBuildingUnits, useBuildings } from '@ppt/api-client';
import { useQueries } from '@tanstack/react-query';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

/**
 * Role keys an announcement can target — `TenantRole` snake_case values as
 * stored in `user_memberships.role`. Platform-level roles are left out.
 */
export const ANNOUNCEMENT_TARGET_ROLES = [
  'owner',
  'owner_delegate',
  'tenant',
  'resident',
  'manager',
  'technical_manager',
  'org_admin',
] as const;

/** The server caps `limit` at 100; stop after 50 pages (5 000 units per building). */
const UNIT_PAGE_SIZE = 100;
const MAX_UNIT_PAGES = 50;

async function listAllUnits(buildingId: string, signal?: AbortSignal): Promise<UnitSummary[]> {
  const all: UnitSummary[] = [];
  for (let page = 0; page < MAX_UNIT_PAGES; page++) {
    const res = await listBuildingUnits(
      buildingId,
      { offset: page * UNIT_PAGE_SIZE, limit: UNIT_PAGE_SIZE },
      signal
    );
    all.push(...res.units);
    if (res.units.length < UNIT_PAGE_SIZE || all.length >= res.total) break;
  }
  return all;
}

export interface AnnouncementTargetOptions {
  buildings: { id: string; name: string }[];
  units: { id: string; name: string; buildingName: string }[];
  /** Targetable roles: `id` is the role key, `name` its translated label. */
  roles: { id: string; name: string }[];
  /** True when the building or unit list failed to load. */
  isError: boolean;
}

export function useAnnouncementTargetOptions(
  targetType: AnnouncementTargetType
): AnnouncementTargetOptions {
  const { t } = useTranslation();
  const roles = useMemo(
    () => ANNOUNCEMENT_TARGET_ROLES.map((key) => ({ id: key, name: t(`shell.roles.${key}`) })),
    [t]
  );

  // The api-client hooks send the tenant header with every request.
  const { data: buildingsData, isError: buildingsError } = useBuildings({ pageSize: 100 });

  const buildings = useMemo(
    () => (buildingsData?.items ?? []).map((b) => ({ id: b.id, name: b.name })),
    [buildingsData]
  );

  // Units cost requests per building, so they load only while the "units"
  // target is selected (the edit page starts from the stored target type).
  const loadUnits = targetType === 'units';

  const unitQueries = useQueries({
    queries: buildings.map((b) => ({
      queryKey: ['buildings', 'detail', b.id, 'units', 'all'],
      queryFn: ({ signal }: { signal?: AbortSignal }) => listAllUnits(b.id, signal),
      enabled: loadUnits,
      staleTime: 60_000,
    })),
  });

  const unitsKey = unitQueries.map((q) => q.dataUpdatedAt).join(',');
  const unitsError = unitQueries.some((q) => q.isError);
  // biome-ignore lint/correctness/useExhaustiveDependencies: unitsKey tracks every query's data
  const units = useMemo(
    () =>
      buildings.flatMap((b, i) =>
        (unitQueries[i]?.data ?? []).map((u) => ({
          id: u.id,
          name: u.designation,
          buildingName: b.name,
        }))
      ),
    [buildings, unitsKey]
  );

  return { buildings, units, roles, isError: buildingsError || unitsError };
}

/**
 * Options for the announcement target selector (UC-06).
 *
 * The create/edit announcement pages used to pass empty `buildings`, `units`
 * and `roles` lists, so only "All users" could ever be targeted. This hook
 * loads the real choices:
 *
 * - buildings: `GET /api/v1/buildings` (first 100, the server's max page)
 * - units: `GET /api/v1/buildings/{id}/units` for each of those buildings,
 *   fetched only while the "units" target is selected
 * - roles: the org membership role keys the server matches against
 *   `user_memberships.role` (see `announcement_targeting_predicate!` in
 *   `crates/db/src/repositories/announcement.rs`)
 */

import type { AnnouncementTargetType } from '@ppt/api-client';
import { createBuildingsApi, getToken } from '@ppt/api-client';
import { useQueries } from '@tanstack/react-query';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useBuildings } from '../../buildings/hooks';

const API_BASE_URL = import.meta.env.VITE_API_BASE_URL ?? '';

/** Org-level roles an announcement can target (values of `user_memberships.role`). */
export const ANNOUNCEMENT_TARGET_ROLES = [
  'owner',
  'owner_delegate',
  'tenant',
  'resident',
  'manager',
  'technical_manager',
  'property_manager',
  'org_admin',
] as const;

export interface AnnouncementTargetOptions {
  buildings: { id: string; name: string }[];
  units: { id: string; name: string; buildingName: string }[];
  roles: { id: string; name: string }[];
}

export function useAnnouncementTargetOptions(
  targetType: AnnouncementTargetType
): AnnouncementTargetOptions {
  const { t } = useTranslation();
  const { data: buildingsData } = useBuildings({ pageSize: 100 });

  const buildings = useMemo(
    () => (buildingsData?.items ?? []).map((b) => ({ id: b.id, name: b.name })),
    [buildingsData]
  );

  const token = getToken() ?? undefined;
  const api = useMemo(
    () => createBuildingsApi({ baseUrl: API_BASE_URL, accessToken: token }),
    [token]
  );
  // Units cost one request per building, so they load only while the "units"
  // target is selected (the edit page starts from the stored target type).
  const loadUnits = targetType === 'units';

  const unitQueries = useQueries({
    queries: buildings.map((b) => ({
      queryKey: ['buildings', 'detail', b.id, 'units', { limit: 100 }],
      queryFn: () => api.listUnits(b.id, { limit: 100 }),
      enabled: loadUnits,
      staleTime: 60_000,
    })),
  });

  const unitsKey = unitQueries.map((q) => q.dataUpdatedAt).join(',');
  // biome-ignore lint/correctness/useExhaustiveDependencies: unitsKey tracks every query's data
  const units = useMemo(
    () =>
      buildings.flatMap((b, i) =>
        (unitQueries[i]?.data?.units ?? []).map((u) => ({
          id: u.id,
          name: u.designation,
          buildingName: b.name,
        }))
      ),
    [buildings, unitsKey]
  );

  const roles = useMemo(
    () => ANNOUNCEMENT_TARGET_ROLES.map((role) => ({ id: role, name: t(`shell.roles.${role}`) })),
    [t]
  );

  return { buildings, units, roles };
}

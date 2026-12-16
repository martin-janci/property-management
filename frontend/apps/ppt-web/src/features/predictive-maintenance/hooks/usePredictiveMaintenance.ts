/**
 * Predictive Maintenance Hooks (Epic 13, Story 13.3)
 */
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { getApiClient } from '../../../lib/api';
import type { Equipment, EquipmentQuery, MaintenancePrediction, PredictionsQuery } from '../types';

// Path is relative to the api-client baseURL (`/api/v1`). Routing through
// `getApiClient()` ensures the shared axios interceptors apply: Bearer-token
// injection, ErrorResponse → ApiError transformation, 401 → onUnauthorized,
// and transient 5xx/429 retry with backoff.
const EQUIPMENT_API = '/ai/equipment';

/**
 * Wire shapes. The backend serializes `db::models::Equipment` /
 * `MaintenancePrediction` with serde defaults (snake_case), so the camelCase
 * domain types must be mapped explicitly — reading `p.riskScore` straight off
 * the response yields `undefined`.
 */
export interface EquipmentWire {
  id: string;
  organization_id: string;
  building_id: string;
  facility_id: string | null;
  name: string;
  category: string;
  manufacturer: string | null;
  model: string | null;
  serial_number: string | null;
  installation_date: string | null;
  warranty_expires: string | null;
  expected_lifespan_years: number | null;
  maintenance_interval_days: number | null;
  last_maintenance_date: string | null;
  next_maintenance_due: string | null;
  status: string;
  notes: string | null;
  created_at: string;
  updated_at: string;
}

export interface MaintenancePredictionWire {
  id: string;
  equipment_id: string;
  risk_score: number;
  predicted_failure_date: string | null;
  confidence: number;
  recommendation: string;
  factors: Record<string, unknown> | null;
  acknowledged: boolean;
  acknowledged_by: string | null;
  action_taken: string | null;
  created_at: string;
  updated_at: string;
}

export function mapEquipment(w: EquipmentWire): Equipment {
  return {
    id: w.id,
    organizationId: w.organization_id,
    buildingId: w.building_id,
    facilityId: w.facility_id ?? null,
    name: w.name,
    category: w.category,
    manufacturer: w.manufacturer ?? null,
    model: w.model ?? null,
    serialNumber: w.serial_number ?? null,
    installationDate: w.installation_date ?? null,
    warrantyExpires: w.warranty_expires ?? null,
    expectedLifespanYears: w.expected_lifespan_years ?? null,
    maintenanceIntervalDays: w.maintenance_interval_days ?? null,
    lastMaintenanceDate: w.last_maintenance_date ?? null,
    nextMaintenanceDue: w.next_maintenance_due ?? null,
    status: w.status,
    notes: w.notes ?? null,
    createdAt: w.created_at,
    updatedAt: w.updated_at,
  };
}

export function mapMaintenancePrediction(w: MaintenancePredictionWire): MaintenancePrediction {
  return {
    id: w.id,
    equipmentId: w.equipment_id,
    riskScore: w.risk_score,
    predictedFailureDate: w.predicted_failure_date ?? null,
    confidence: w.confidence,
    recommendation: w.recommendation,
    factors: w.factors ?? {},
    acknowledged: w.acknowledged,
    acknowledgedBy: w.acknowledged_by ?? null,
    actionTaken: w.action_taken ?? null,
    createdAt: w.created_at,
    updatedAt: w.updated_at,
  };
}

export const predictiveKeys = {
  all: ['predictive-maintenance'] as const,
  equipment: (q?: EquipmentQuery) => [...predictiveKeys.all, 'equipment', q] as const,
  predictions: (q?: PredictionsQuery) => [...predictiveKeys.all, 'predictions', q] as const,
  needingMaintenance: (daysAhead?: number) =>
    [...predictiveKeys.all, 'needing-maintenance', daysAhead] as const,
};

export function useEquipmentList(query?: EquipmentQuery) {
  const params = new URLSearchParams();
  if (query?.buildingId) params.set('building_id', query.buildingId);
  if (query?.category) params.set('category', query.category);
  if (query?.status) params.set('status', query.status);
  if (query?.limit) params.set('limit', String(query.limit));
  if (query?.offset) params.set('offset', String(query.offset));
  const qs = params.toString();

  return useQuery({
    queryKey: predictiveKeys.equipment(query),
    queryFn: async () => {
      const res = await getApiClient().get<{ equipment: EquipmentWire[] }>(
        `${EQUIPMENT_API}${qs ? `?${qs}` : ''}`
      );
      return { equipment: (res.data.equipment ?? []).map(mapEquipment) };
    },
    staleTime: 60 * 1000,
  });
}

export function useMaintenancePredictions(query?: PredictionsQuery) {
  const params = new URLSearchParams();
  if (query?.limit) params.set('limit', String(query.limit));
  const qs = params.toString();

  return useQuery({
    queryKey: predictiveKeys.predictions(query),
    queryFn: async () => {
      const res = await getApiClient().get<{ predictions: MaintenancePredictionWire[] }>(
        `${EQUIPMENT_API}/predictions${qs ? `?${qs}` : ''}`
      );
      const predictions = (res.data.predictions ?? []).map(mapMaintenancePrediction);
      // `GET /ai/equipment/predictions` has no equipment filter (it takes only
      // `limit`), so selecting an equipment row narrows the list client-side —
      // otherwise the selection silently had no effect on the predictions.
      const equipmentId = query?.equipmentId;
      return {
        predictions: equipmentId
          ? predictions.filter((p) => p.equipmentId === equipmentId)
          : predictions,
      };
    },
    staleTime: 60 * 1000,
  });
}

export function useNeedingMaintenance(daysAhead = 30) {
  return useQuery({
    queryKey: predictiveKeys.needingMaintenance(daysAhead),
    queryFn: async () => {
      const res = await getApiClient().get<{ equipment: EquipmentWire[] }>(
        `${EQUIPMENT_API}/needing-maintenance?days_ahead=${daysAhead}`
      );
      return { equipment: (res.data.equipment ?? []).map(mapEquipment) };
    },
    staleTime: 5 * 60 * 1000,
  });
}

export function useAcknowledgeMaintenancePrediction() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (predictionId: string) => {
      const res = await getApiClient().post<MaintenancePredictionWire>(
        `${EQUIPMENT_API}/predictions/${predictionId}/acknowledge`,
        {}
      );
      return mapMaintenancePrediction(res.data);
    },
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: predictiveKeys.all });
    },
  });
}

/**
 * Building Registries API Client
 *
 * API functions for managing building registries - pets and vehicles (Epic 57).
 */

import { getOrg } from '../auth';
import type { ApiConfig } from '../index';
import type {
  BuildingRegistryRules,
  CreateParkingSpotRequest,
  CreatePetRegistrationRequest,
  CreateRegistrationResponse,
  CreateVehicleRegistrationRequest,
  ListParkingSpotsParams,
  ListRegistrationsParams,
  ParkingSpot,
  ParkingSpotListResponse,
  PetRegistrationListResponse,
  PetRegistrationWithDetails,
  RegistryMessageResponse,
  ReviewRegistrationRequest,
  UpdatePetRegistrationRequest,
  UpdateRegistryRulesRequest,
  UpdateVehicleRegistrationRequest,
  VehicleRegistrationListResponse,
  VehicleRegistrationWithDetails,
} from './types';

// Fall back to the active org for `X-Tenant-ID`: the registry routes resolve
// the tenant through `RlsConnection` / `TenantExtractor`, which answer 400
// without the header on hosts that do not pin a tenant.
const buildHeaders = (config: ApiConfig): HeadersInit => {
  const tenantId = config.tenantId ?? getOrg() ?? undefined;
  return {
    'Content-Type': 'application/json',
    ...(config.accessToken && { Authorization: `Bearer ${config.accessToken}` }),
    ...(tenantId && { 'X-Tenant-ID': tenantId }),
  };
};

const handleResponse = async <T>(response: Response): Promise<T> => {
  if (!response.ok) {
    const error = await response.json().catch(() => ({ message: 'Unknown error' }));
    throw new Error(error.message || `HTTP ${response.status}`);
  }
  return response.json();
};

/** Backend `ParkingSpot` / `ParkingSpotWithDetails` row (snake_case). */
interface BackendParkingSpot {
  id: string;
  building_id: string;
  spot_number: string;
  floor_level?: string | null;
  assigned_to_unit_id?: string | null;
  created_at: string;
  updated_at: string;
}

/** Backend `ParkingSpotListResponse`. */
interface BackendParkingSpotListResponse {
  spots: BackendParkingSpot[];
  total: number;
}

const toParkingSpot = (spot: BackendParkingSpot): ParkingSpot => ({
  id: spot.id,
  buildingId: spot.building_id,
  spotNumber: spot.spot_number,
  level: spot.floor_level ?? undefined,
  isAssigned: spot.assigned_to_unit_id != null,
  createdAt: spot.created_at,
  updatedAt: spot.updated_at,
});

export const createRegistryApi = (config: ApiConfig) => {
  const baseUrl = `${config.baseUrl}/api/v1/registry`;
  const headers = buildHeaders(config);

  return {
    // ========================================================================
    // Pet Registration Operations (Story 57.1, 57.2, 57.3)
    // ========================================================================

    pets: {
      /**
       * List all pet registrations (managers)
       */
      list: async (params?: ListRegistrationsParams): Promise<PetRegistrationListResponse> => {
        const searchParams = new URLSearchParams();
        if (params?.page) searchParams.set('page', params.page.toString());
        if (params?.pageSize) searchParams.set('pageSize', params.pageSize.toString());
        if (params?.status) searchParams.set('status', params.status);
        if (params?.unitId) searchParams.set('unitId', params.unitId);
        if (params?.ownerId) searchParams.set('ownerId', params.ownerId);
        if (params?.search) searchParams.set('search', params.search);

        const url = searchParams.toString() ? `${baseUrl}/pets?${searchParams}` : `${baseUrl}/pets`;
        const response = await fetch(url, { headers });
        return handleResponse(response);
      },

      /**
       * Get pet registration details
       */
      get: async (id: string): Promise<PetRegistrationWithDetails> => {
        const response = await fetch(`${baseUrl}/pets/${id}`, { headers });
        return handleResponse(response);
      },

      /**
       * Create pet registration
       */
      create: async (data: CreatePetRegistrationRequest): Promise<CreateRegistrationResponse> => {
        const response = await fetch(`${baseUrl}/pets`, {
          method: 'POST',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },

      /**
       * Update pet registration (pending only)
       */
      update: async (
        id: string,
        data: UpdatePetRegistrationRequest
      ): Promise<RegistryMessageResponse> => {
        const response = await fetch(`${baseUrl}/pets/${id}`, {
          method: 'PUT',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },

      /**
       * Delete pet registration (pending only)
       */
      delete: async (id: string): Promise<void> => {
        const response = await fetch(`${baseUrl}/pets/${id}`, {
          method: 'DELETE',
          headers,
        });
        if (!response.ok) {
          const error = await response.json().catch(() => ({ message: 'Unknown error' }));
          throw new Error(error.message || `HTTP ${response.status}`);
        }
      },

      /**
       * Review pet registration (approve/reject - managers only)
       */
      review: async (
        id: string,
        data: ReviewRegistrationRequest
      ): Promise<RegistryMessageResponse> => {
        const response = await fetch(`${baseUrl}/pets/${id}/review`, {
          method: 'POST',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },

      /**
       * List my pet registrations (resident view)
       */
      listMy: async (params?: {
        page?: number;
        pageSize?: number;
        status?: string;
      }): Promise<PetRegistrationListResponse> => {
        const searchParams = new URLSearchParams();
        if (params?.page) searchParams.set('page', params.page.toString());
        if (params?.pageSize) searchParams.set('pageSize', params.pageSize.toString());
        if (params?.status) searchParams.set('status', params.status);

        const url = searchParams.toString()
          ? `${baseUrl}/pets/my?${searchParams}`
          : `${baseUrl}/pets/my`;
        const response = await fetch(url, { headers });
        return handleResponse(response);
      },
    },

    // ========================================================================
    // Vehicle Registration Operations (Story 57.4, 57.5)
    // ========================================================================

    vehicles: {
      /**
       * List all vehicle registrations (managers)
       */
      list: async (params?: ListRegistrationsParams): Promise<VehicleRegistrationListResponse> => {
        const searchParams = new URLSearchParams();
        if (params?.page) searchParams.set('page', params.page.toString());
        if (params?.pageSize) searchParams.set('pageSize', params.pageSize.toString());
        if (params?.status) searchParams.set('status', params.status);
        if (params?.unitId) searchParams.set('unitId', params.unitId);
        if (params?.ownerId) searchParams.set('ownerId', params.ownerId);
        if (params?.search) searchParams.set('search', params.search);

        const url = searchParams.toString()
          ? `${baseUrl}/vehicles?${searchParams}`
          : `${baseUrl}/vehicles`;
        const response = await fetch(url, { headers });
        return handleResponse(response);
      },

      /**
       * Get vehicle registration details
       */
      get: async (id: string): Promise<VehicleRegistrationWithDetails> => {
        const response = await fetch(`${baseUrl}/vehicles/${id}`, { headers });
        return handleResponse(response);
      },

      /**
       * Create vehicle registration
       */
      create: async (
        data: CreateVehicleRegistrationRequest
      ): Promise<CreateRegistrationResponse> => {
        const response = await fetch(`${baseUrl}/vehicles`, {
          method: 'POST',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },

      /**
       * Update vehicle registration (pending only)
       */
      update: async (
        id: string,
        data: UpdateVehicleRegistrationRequest
      ): Promise<RegistryMessageResponse> => {
        const response = await fetch(`${baseUrl}/vehicles/${id}`, {
          method: 'PUT',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },

      /**
       * Delete vehicle registration (pending only)
       */
      delete: async (id: string): Promise<void> => {
        const response = await fetch(`${baseUrl}/vehicles/${id}`, {
          method: 'DELETE',
          headers,
        });
        if (!response.ok) {
          const error = await response.json().catch(() => ({ message: 'Unknown error' }));
          throw new Error(error.message || `HTTP ${response.status}`);
        }
      },

      /**
       * Review vehicle registration (approve/reject - managers only)
       */
      review: async (
        id: string,
        data: ReviewRegistrationRequest
      ): Promise<RegistryMessageResponse> => {
        const response = await fetch(`${baseUrl}/vehicles/${id}/review`, {
          method: 'POST',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },

      /**
       * List my vehicle registrations (resident view)
       */
      listMy: async (params?: {
        page?: number;
        pageSize?: number;
        status?: string;
      }): Promise<VehicleRegistrationListResponse> => {
        const searchParams = new URLSearchParams();
        if (params?.page) searchParams.set('page', params.page.toString());
        if (params?.pageSize) searchParams.set('pageSize', params.pageSize.toString());
        if (params?.status) searchParams.set('status', params.status);

        const url = searchParams.toString()
          ? `${baseUrl}/vehicles/my?${searchParams}`
          : `${baseUrl}/vehicles/my`;
        const response = await fetch(url, { headers });
        return handleResponse(response);
      },
    },

    // ========================================================================
    // Parking Spot Operations (Story 57.6)
    // ========================================================================

    // Backend: `/api/v1/registry/parking-spots[/{id}]` (routes/registry.rs) —
    // there is no building-nested parking route; the building is a
    // `building_id` query filter on list and a body field on create. The
    // backend speaks snake_case (`ParkingSpotWithDetails`), so responses are
    // adapted to the client's camelCase `ParkingSpot` here.
    parkingSpots: {
      /**
       * List parking spots in building
       *
       * `level` / `zone` filters are not supported by the backend
       * (`ParkingSpotQuery` has building_id, is_available, is_covered,
       * limit, offset) and are ignored.
       */
      list: async (
        buildingId: string,
        params?: ListParkingSpotsParams
      ): Promise<ParkingSpotListResponse> => {
        const page = params?.page && params.page > 0 ? params.page : 1;
        const pageSize = params?.pageSize && params.pageSize > 0 ? params.pageSize : 50;
        const searchParams = new URLSearchParams();
        searchParams.set('building_id', buildingId);
        if (params?.available !== undefined)
          searchParams.set('is_available', params.available.toString());
        searchParams.set('limit', pageSize.toString());
        searchParams.set('offset', ((page - 1) * pageSize).toString());

        const response = await fetch(`${baseUrl}/parking-spots?${searchParams}`, { headers });
        const body = await handleResponse<BackendParkingSpotListResponse>(response);
        return {
          items: (body.spots ?? []).map(toParkingSpot),
          total: body.total,
          page,
          pageSize,
          totalPages: Math.max(1, Math.ceil(body.total / pageSize)),
        };
      },

      /**
       * Create parking spot
       *
       * `zone` has no backend column and is not sent.
       */
      create: async (buildingId: string, data: CreateParkingSpotRequest): Promise<ParkingSpot> => {
        const response = await fetch(`${baseUrl}/parking-spots`, {
          method: 'POST',
          headers,
          body: JSON.stringify({
            building_id: buildingId,
            spot_number: data.spotNumber,
            floor_level: data.level,
          }),
        });
        const body = await handleResponse<{ spot: BackendParkingSpot }>(response);
        return toParkingSpot(body.spot);
      },

      /**
       * Delete parking spot (unassigned only)
       *
       * `buildingId` is kept for API compatibility (cache invalidation in the
       * hooks); the backend route is keyed by spot id only.
       */
      delete: async (_buildingId: string, spotId: string): Promise<void> => {
        const response = await fetch(`${baseUrl}/parking-spots/${spotId}`, {
          method: 'DELETE',
          headers,
        });
        if (!response.ok) {
          const error = await response.json().catch(() => ({ message: 'Unknown error' }));
          throw new Error(error.message || `HTTP ${response.status}`);
        }
      },
    },

    // ========================================================================
    // Building Registry Rules (Story 57.7)
    // ========================================================================

    rules: {
      /**
       * Get registry rules for building
       */
      get: async (buildingId: string): Promise<BuildingRegistryRules> => {
        const response = await fetch(`${baseUrl}/buildings/${buildingId}/rules`, { headers });
        return handleResponse(response);
      },

      /**
       * Update registry rules (managers only)
       */
      update: async (
        buildingId: string,
        data: UpdateRegistryRulesRequest
      ): Promise<BuildingRegistryRules> => {
        const response = await fetch(`${baseUrl}/buildings/${buildingId}/rules`, {
          method: 'PUT',
          headers,
          body: JSON.stringify(data),
        });
        return handleResponse(response);
      },
    },
  };
};

export type RegistryApi = ReturnType<typeof createRegistryApi>;

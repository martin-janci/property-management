/**
 * Parking-spot routes of the registry client (round 34).
 *
 * The api-server serves parking spots at `/api/v1/registry/parking-spots[/{id}]`
 * (routes/registry.rs) with the building as a `building_id` query filter —
 * there is no building-nested route — and speaks snake_case.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { createRegistryApi } from './api';

let fetchMock: ReturnType<typeof vi.fn>;

const spotRow = {
  id: 's-1',
  tenant_id: 't-1',
  building_id: 'b-1',
  spot_number: 'P12',
  spot_type: 'standard',
  floor_level: '-1',
  is_covered: true,
  is_reserved: false,
  assigned_to_unit_id: 'u-1',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-02T00:00:00Z',
};

beforeEach(() => {
  fetchMock = vi.fn();
  vi.stubGlobal('fetch', fetchMock);
});

const api = () => createRegistryApi({ baseUrl: 'http://api', accessToken: 'tok' });

describe('registry parking spots', () => {
  it('lists via /registry/parking-spots with building_id + limit/offset and adapts rows', async () => {
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ spots: [spotRow], total: 3 }) });

    const res = await api().parkingSpots.list('b-1', { page: 2, pageSize: 2, available: true });

    const url = new URL(String(fetchMock.mock.calls[0][0]));
    expect(url.pathname).toBe('/api/v1/registry/parking-spots');
    expect(url.searchParams.get('building_id')).toBe('b-1');
    expect(url.searchParams.get('is_available')).toBe('true');
    expect(url.searchParams.get('limit')).toBe('2');
    expect(url.searchParams.get('offset')).toBe('2');
    expect(res).toEqual({
      items: [
        {
          id: 's-1',
          buildingId: 'b-1',
          spotNumber: 'P12',
          level: '-1',
          isAssigned: true,
          createdAt: '2026-01-01T00:00:00Z',
          updatedAt: '2026-01-02T00:00:00Z',
        },
      ],
      total: 3,
      page: 2,
      pageSize: 2,
      totalPages: 2,
    });
  });

  it('creates via POST /registry/parking-spots with building_id in the body', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      json: async () => ({ message: 'ok', spot: { ...spotRow, assigned_to_unit_id: null } }),
    });

    const spot = await api().parkingSpots.create('b-1', { spotNumber: 'P12', level: '-1' });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe('http://api/api/v1/registry/parking-spots');
    expect(init.method).toBe('POST');
    expect(JSON.parse(init.body)).toEqual({
      building_id: 'b-1',
      spot_number: 'P12',
      floor_level: '-1',
    });
    expect(spot.isAssigned).toBe(false);
  });

  it('deletes via DELETE /registry/parking-spots/{id}', async () => {
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({}) });

    await api().parkingSpots.delete('b-1', 's-1');

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe('http://api/api/v1/registry/parking-spots/s-1');
    expect(init.method).toBe('DELETE');
  });
});

/**
 * Contract tests for the reality-server wire mappers in
 * `@ppt/reality-api-client` (listing search + saved-search criteria).
 * reality-server speaks snake_case (no serde `rename_all`) and silently drops
 * unknown query keys, so these pin the exact field names it reads.
 */

import {
  buildListingSearchQuery,
  criteriaToFilters,
  filtersToCriteria,
  mapListingSearchResponse,
  mapWireSavedSearch,
} from '@ppt/reality-api-client';
import { describe, expect, it } from 'vitest';

describe('buildListingSearchQuery', () => {
  it('sends snake_case params the server understands', () => {
    const qs = new URLSearchParams(
      buildListingSearchQuery(
        {
          query: 'center',
          transactionType: 'rent',
          propertyType: ['apartment', 'house'],
          priceMin: 100,
          priceMax: 500,
          areaMin: 30,
          roomsMax: 3,
          city: 'Bratislava',
          sortBy: 'price',
          sortOrder: 'desc',
        },
        2,
        10
      )
    );
    expect(Object.fromEntries(qs)).toEqual({
      page: '2',
      limit: '10',
      q: 'center',
      transaction_type: 'rent',
      property_type: 'apartment',
      price_min: '100',
      price_max: '500',
      area_min: '30',
      rooms_max: '3',
      city: 'Bratislava',
      sort: 'price_desc',
    });
  });
});

describe('mapListingSearchResponse', () => {
  it('maps the {listings,total,page,limit} envelope into PaginatedListings', () => {
    const out = mapListingSearchResponse(
      {
        listings: [
          {
            id: 'id-1',
            title: 'Flat',
            slug: 'flat-id-1',
            price: 450,
            currency: 'EUR',
            area: 55,
            rooms: 2,
            city: 'Košice',
            photo_url: 'https://cdn/x.jpg',
            property_type: 'apartment',
            transaction_type: 'rent',
            published_at: '2026-01-01T00:00:00Z',
          },
        ],
        total: 41,
        page: 1,
        limit: 20,
      },
      20
    );
    expect(out.totalPages).toBe(3);
    expect(out.pageSize).toBe(20);
    expect(out.data).toHaveLength(1);
    expect(out.data[0]).toMatchObject({
      slug: 'flat-id-1',
      propertyType: 'apartment',
      transactionType: 'rent',
      area: 55,
      address: { city: 'Košice' },
      primaryPhoto: { url: 'https://cdn/x.jpg' },
    });
  });
});

describe('saved-search criteria', () => {
  it('round-trips filters through snake_case criteria', () => {
    const filters = {
      transactionType: 'sale' as const,
      propertyType: ['house' as const],
      priceMax: 200000,
      city: 'Žilina',
    };
    const criteria = filtersToCriteria(filters);
    expect(criteria).toEqual({
      transaction_type: 'sale',
      property_type: 'house',
      price_max: 200000,
      city: 'Žilina',
    });
    expect(criteriaToFilters(criteria)).toEqual(filters);
  });

  it('maps a wire PortalSavedSearch into the client shape', () => {
    const s = mapWireSavedSearch({
      id: 's1',
      name: 'Rent BA',
      criteria: { transaction_type: 'rent', city: 'Bratislava' },
      alerts_enabled: true,
      alert_frequency: 'weekly',
      last_alert_sent_at: null,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-02T00:00:00Z',
    });
    expect(s).toMatchObject({
      id: 's1',
      alertsEnabled: true,
      alertFrequency: 'weekly',
      filters: { transactionType: 'rent', city: 'Bratislava' },
      updatedAt: '2026-01-02T00:00:00Z',
    });
  });
});

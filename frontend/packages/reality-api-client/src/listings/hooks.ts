/**
 * Reality Portal Listing Hooks
 *
 * React Query hooks for property listings API (Epic 44).
 */

'use client';

import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { getApiBase, portalFetch } from '../config';
import type {
  CategoryCount,
  FeaturedListingsResponse,
  ListingDetail,
  ListingFilters,
  PaginatedListings,
  SearchSuggestion,
} from './types';
import {
  buildListingSearchQuery,
  filtersToCriteria,
  type ListingSearchResponseWire,
  mapListingSearchResponse,
  mapSuggestionsResponse,
  mapWireListingDetail,
  type SuggestionsResponseWire,
} from './wire';

// Listings Search with Pagination
// Keyed on the wire criteria actually sent, so client-only filter fields the
// server ignores (e.g. `features`, `district`) don't fragment the cache.
export function useListings(filters: ListingFilters = {}, page = 1, pageSize = 20) {
  return useQuery({
    queryKey: ['listings', filtersToCriteria(filters), page],
    queryFn: async (): Promise<PaginatedListings> => {
      const queryString = buildListingSearchQuery(filters, page, pageSize);
      const response = await portalFetch(`${getApiBase()}/api/v1/listings?${queryString}`, {
        credentials: 'include',
      });
      if (!response.ok) throw new Error('Failed to fetch listings');
      // Server answers `{ listings, total, page, limit }` with snake_case rows.
      const wire: ListingSearchResponseWire = await response.json();
      return mapListingSearchResponse(wire, pageSize);
    },
  });
}

// Infinite scroll listings
export function useInfiniteListings(filters: ListingFilters = {}, pageSize = 20) {
  return useInfiniteQuery({
    queryKey: ['listings-infinite', filtersToCriteria(filters)],
    queryFn: async ({ pageParam = 1 }): Promise<PaginatedListings> => {
      const queryString = buildListingSearchQuery(filters, pageParam, pageSize);
      const response = await portalFetch(`${getApiBase()}/api/v1/listings?${queryString}`, {
        credentials: 'include',
      });
      if (!response.ok) throw new Error('Failed to fetch listings');
      // Server answers `{ listings, total, page, limit }` with snake_case rows.
      const wire: ListingSearchResponseWire = await response.json();
      return mapListingSearchResponse(wire, pageSize);
    },
    getNextPageParam: (lastPage) => {
      if (lastPage.page < lastPage.totalPages) {
        return lastPage.page + 1;
      }
      return undefined;
    },
    initialPageParam: 1,
  });
}

// Single Listing Detail
export function useListing(slug: string) {
  return useQuery({
    queryKey: ['listing', slug],
    queryFn: async (): Promise<ListingDetail> => {
      const response = await portalFetch(
        `${getApiBase()}/api/v1/listings/${encodeURIComponent(slug)}`,
        {
          credentials: 'include',
        }
      );
      if (!response.ok) throw new Error('Failed to fetch listing');
      // The server answers a FLAT snake_case DTO (`address` is a string,
      // `photos` / `features` are string arrays); casting it to the nested
      // camelCase `ListingDetail` left every consumer reading undefined.
      const detail = mapWireListingDetail(await response.json());
      if (!detail) throw new Error('Malformed listing response');
      return detail;
    },
    enabled: !!slug,
  });
}

// Featured Listings (for homepage)
export function useFeaturedListings() {
  return useQuery({
    queryKey: ['featured-listings'],
    queryFn: async (): Promise<FeaturedListingsResponse> => {
      const response = await portalFetch(`${getApiBase()}/api/v1/listings/featured`, {
        credentials: 'include',
      });
      if (!response.ok) throw new Error('Failed to fetch featured listings');
      return response.json();
    },
    staleTime: 5 * 60 * 1000, // 5 minutes
  });
}

// Category Counts (for homepage)
export function useCategoryCounts() {
  return useQuery({
    queryKey: ['category-counts'],
    queryFn: async (): Promise<CategoryCount[]> => {
      const response = await portalFetch(`${getApiBase()}/api/v1/listings/categories`, {
        credentials: 'include',
      });
      if (!response.ok) throw new Error('Failed to fetch category counts');
      return response.json();
    },
    staleTime: 10 * 60 * 1000, // 10 minutes
  });
}

// Search Suggestions (autocomplete)
export function useSearchSuggestions(query: string) {
  return useQuery({
    queryKey: ['search-suggestions', query],
    queryFn: async (): Promise<SearchSuggestion[]> => {
      const response = await portalFetch(
        `${getApiBase()}/api/v1/listings/suggestions?q=${encodeURIComponent(query)}`,
        { credentials: 'include' }
      );
      if (!response.ok) throw new Error('Failed to fetch suggestions');
      // Server returns `{ cities, popular_searches }`, not SearchSuggestion[].
      return mapSuggestionsResponse((await response.json()) as SuggestionsResponseWire, query);
    },
    enabled: query.length >= 2,
    staleTime: 30 * 1000, // 30 seconds
  });
}

// Toggle Favorite
export function useToggleFavorite() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: async ({
      listingId,
      isFavorite,
    }: {
      listingId: string;
      isFavorite: boolean;
    }): Promise<void> => {
      // reality-server's add handler takes `Json<AddFavorite>`, which axum
      // rejects with 415 unless the request carries a JSON content type and
      // body — so POST must send `{}` (DELETE has no body).
      const init: RequestInit = isFavorite
        ? { method: 'DELETE', credentials: 'include' }
        : {
            method: 'POST',
            credentials: 'include',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({}),
          };
      const response = await portalFetch(`${getApiBase()}/api/v1/favorites/${listingId}`, init);
      if (!response.ok) throw new Error('Failed to toggle favorite');
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ['listings'] });
      queryClient.invalidateQueries({ queryKey: ['listings-infinite'] });
      queryClient.invalidateQueries({ queryKey: ['favorites'] });
    },
  });
}

// Record Listing View (analytics)
export function useRecordView() {
  return useMutation({
    mutationFn: async (listingId: string): Promise<void> => {
      await portalFetch(`${getApiBase()}/api/v1/listings/${listingId}/view`, {
        method: 'POST',
        credentials: 'include',
      });
    },
  });
}

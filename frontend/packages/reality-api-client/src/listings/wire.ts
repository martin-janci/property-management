/**
 * Wire <-> client mapping for reality-server listing search.
 *
 * reality-server's `ListingSearchRequest` / `PublicListingQuery` and
 * `ListingSearchResponse` / `ListingSummary` have no serde `rename_all`, so
 * they speak snake_case on the wire. Unknown query keys are silently dropped
 * by serde, which is why the old camelCase params (`priceMax`, `pageSize`, …)
 * were ignored. These helpers translate at the client boundary so components
 * keep consuming the camelCase {@link ListingFilters} / {@link ListingSummary}.
 */

import type {
  ListingFilters,
  ListingSortField,
  ListingSummary,
  PaginatedListings,
  PropertyType,
  SearchSuggestion,
  TransactionType,
} from './types';

/**
 * Snake_case search criteria as understood by reality-server
 * (`PublicListingQuery`). Also the persisted shape of a saved search's
 * `criteria`, which the alert worker deserializes into `PublicListingQuery`.
 */
export interface ListingSearchCriteriaWire {
  q?: string;
  property_type?: string;
  transaction_type?: string;
  price_min?: number;
  price_max?: number;
  area_min?: number;
  area_max?: number;
  rooms_min?: number;
  rooms_max?: number;
  city?: string;
  country?: string;
  sort?: string;
}

/** One row of `ListingSearchResponse.listings` exactly as on the wire. */
export interface ListingSummaryWire {
  id: string;
  title: string;
  slug: string;
  description?: string | null;
  price: number;
  currency: string;
  area?: number | null;
  rooms?: number | null;
  city: string;
  photo_url?: string | null;
  property_type: string;
  transaction_type: string;
  published_at: string;
}

/** `GET /api/v1/listings` response exactly as on the wire. */
export interface ListingSearchResponseWire {
  listings: ListingSummaryWire[];
  total: number;
  page: number;
  limit: number;
}

/**
 * Map `sortBy` + `sortOrder` onto the server's single `sort` value
 * (`price_asc`, `price_desc`, `date_desc`, `area_asc`). Combinations the
 * server can't express fall back to its default ordering (undefined).
 */
function toServerSort(sortBy?: ListingSortField, sortOrder?: 'asc' | 'desc'): string | undefined {
  switch (sortBy) {
    case 'price':
      return sortOrder === 'desc' ? 'price_desc' : 'price_asc';
    case 'area':
      return 'area_asc';
    case 'createdAt':
    case 'updatedAt':
      return 'date_desc';
    default:
      return undefined;
  }
}

function fromServerSort(
  sort?: string
): Pick<ListingFilters, 'sortBy' | 'sortOrder'> | Record<string, never> {
  switch (sort) {
    case 'price_asc':
      return { sortBy: 'price', sortOrder: 'asc' };
    case 'price_desc':
      return { sortBy: 'price', sortOrder: 'desc' };
    case 'area_asc':
      return { sortBy: 'area', sortOrder: 'asc' };
    case 'date_desc':
      return { sortBy: 'createdAt', sortOrder: 'desc' };
    default:
      return {};
  }
}

/**
 * Convert client filters to the server's snake_case criteria.
 *
 * The server takes a single `property_type`, so only the first selected type
 * is sent. `bedroomsMin`, `district` and `features` have no server-side
 * filter and are dropped.
 */
export function filtersToCriteria(filters: ListingFilters): ListingSearchCriteriaWire {
  const c: ListingSearchCriteriaWire = {};
  if (filters.query) c.q = filters.query;
  if (filters.propertyType?.length) c.property_type = filters.propertyType[0];
  if (filters.transactionType) c.transaction_type = filters.transactionType;
  if (filters.priceMin !== undefined) c.price_min = filters.priceMin;
  if (filters.priceMax !== undefined) c.price_max = filters.priceMax;
  if (filters.areaMin !== undefined) c.area_min = filters.areaMin;
  if (filters.areaMax !== undefined) c.area_max = filters.areaMax;
  if (filters.roomsMin !== undefined) c.rooms_min = filters.roomsMin;
  if (filters.roomsMax !== undefined) c.rooms_max = filters.roomsMax;
  if (filters.city) c.city = filters.city;
  const sort = toServerSort(filters.sortBy, filters.sortOrder);
  if (sort) c.sort = sort;
  return c;
}

/** Convert persisted snake_case criteria back into client filters. */
export function criteriaToFilters(criteria: unknown): ListingFilters {
  if (!criteria || typeof criteria !== 'object') return {};
  const c = criteria as ListingSearchCriteriaWire;
  const f: ListingFilters = {};
  if (c.q) f.query = c.q;
  if (c.property_type) f.propertyType = [c.property_type as PropertyType];
  if (c.transaction_type) f.transactionType = c.transaction_type as TransactionType;
  if (c.price_min != null) f.priceMin = c.price_min;
  if (c.price_max != null) f.priceMax = c.price_max;
  if (c.area_min != null) f.areaMin = c.area_min;
  if (c.area_max != null) f.areaMax = c.area_max;
  if (c.rooms_min != null) f.roomsMin = c.rooms_min;
  if (c.rooms_max != null) f.roomsMax = c.rooms_max;
  if (c.city) f.city = c.city;
  return { ...f, ...fromServerSort(c.sort) };
}

/** Build the `GET /api/v1/listings` query string in the server's snake_case. */
export function buildListingSearchQuery(filters: ListingFilters, page = 1, pageSize = 20): string {
  const params = new URLSearchParams();
  params.set('page', String(page));
  params.set('limit', String(pageSize));
  for (const [key, value] of Object.entries(filtersToCriteria(filters))) {
    if (value !== undefined) params.set(key, String(value));
  }
  return params.toString();
}

/**
 * Build the single primary photo a summary DTO exposes via its flat
 * `photo_url` (the URL doubles as the thumbnail). Shared by the search and
 * favorites mappers.
 */
export function primaryPhotoFromUrl(
  id: string,
  url: string | null | undefined
): ListingSummary['primaryPhoto'] {
  return url ? { id, url, thumbnailUrl: url, isPrimary: true, order: 0 } : undefined;
}

/** Map a wire search row into the client {@link ListingSummary}. */
export function mapWireListingSummary(w: ListingSummaryWire): ListingSummary {
  return {
    id: w.id,
    title: w.title,
    slug: w.slug,
    propertyType: w.property_type as PropertyType,
    transactionType: w.transaction_type as TransactionType,
    // Search only ever returns publicly visible (active) listings.
    status: 'active',
    price: w.price,
    currency: w.currency,
    area: w.area ?? 0,
    rooms: w.rooms ?? undefined,
    address: { city: w.city, country: '' },
    primaryPhoto: primaryPhotoFromUrl(w.id, w.photo_url),
    isFeatured: false,
    createdAt: w.published_at,
    updatedAt: w.published_at,
  };
}

/** Map the wire search response into the client {@link PaginatedListings}. */
export function mapListingSearchResponse(
  w: ListingSearchResponseWire,
  requestedPageSize: number
): PaginatedListings {
  const pageSize = w.limit > 0 ? w.limit : requestedPageSize;
  const total = w.total ?? 0;
  return {
    data: (w.listings ?? []).map(mapWireListingSummary),
    total,
    page: w.page,
    pageSize,
    totalPages: Math.max(1, Math.ceil(total / pageSize)),
  };
}

/**
 * Wire shape of `GET /api/v1/listings/suggestions` (reality-server
 * `SuggestionsResponse`, snake_case). The server does not filter by `q`.
 */
export interface SuggestionsResponseWire {
  cities?: string[];
  popular_searches?: string[];
}

/**
 * Map the server's `{ cities, popular_searches }` into the flat
 * {@link SearchSuggestion} list the autocomplete renders. Because the server
 * ignores the typed query, entries are filtered client-side by a
 * case-insensitive substring match on `query` (an empty query keeps all).
 */
export function mapSuggestionsResponse(
  raw: SuggestionsResponseWire | null | undefined,
  query = ''
): SearchSuggestion[] {
  const needle = query.trim().toLocaleLowerCase();
  const matches = (value: string) => !needle || value.toLocaleLowerCase().includes(needle);
  const strings = (value: unknown): string[] =>
    Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string' && v !== '') : [];

  const cities = strings(raw?.cities)
    .filter(matches)
    .map((city): SearchSuggestion => ({ type: 'city', value: city, label: city }));
  const popular = strings(raw?.popular_searches)
    .filter(matches)
    .map((phrase): SearchSuggestion => ({ type: 'popular', value: phrase, label: phrase }));
  return [...cities, ...popular];
}

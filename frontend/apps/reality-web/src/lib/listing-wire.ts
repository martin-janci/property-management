/**
 * Wire → client mapper for reality-server's listing detail DTO.
 *
 * `GET /api/v1/listings/{id}` (reality-server `routes/listings.rs`,
 * `ListingDetail`) answers with a FLAT snake_case body:
 *
 *   { id, title, description, price, currency, area, rooms, bathrooms, floor,
 *     total_floors, address: "<street>, <zip> <city>", city, country, latitude,
 *     longitude, property_type, transaction_type, photos: string[],
 *     features: string[], published_at, view_count }
 *
 * The web client model (`ListingDetail` / `ListingSummary` from
 * `@ppt/reality-api-client`) is nested camelCase (`slug`, `address: { city,
 * country }`, `photos: ListingPhoto[]`, `features: { balcony: true }`). The
 * search endpoint already has such a mapper (`mapWireListingSummary`); the
 * detail endpoint had none, so the shape guards (`parseListingDetail`,
 * `parseListingSummary`) rejected EVERY real response — the public listing
 * detail page answered 404 for every listing and shared-comparison links never
 * loaded. This module is the single place that translates the detail wire
 * shape.
 *
 * Pure (no React / next imports) so it is usable from both the server page and
 * client components.
 */

import type {
  ListingAgent,
  ListingDetail,
  ListingFeatures,
  ListingPhoto,
  PropertyType,
  TransactionType,
} from '@ppt/reality-api-client';

const FEATURE_KEYS: ReadonlySet<string> = new Set<keyof ListingFeatures>([
  'balcony',
  'terrace',
  'garden',
  'parking',
  'garage',
  'elevator',
  'cellar',
  'airConditioning',
  'furnished',
  'petFriendly',
  'disabledAccess',
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

function optionalNumber(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

/**
 * Mirror of reality-server's `util::slug::listing_slug`: lowercase, ASCII
 * alphanumerics kept, every other run collapsed to one hyphen, UUID appended.
 * Degrades to the bare UUID when the title slugifies to nothing. Only the
 * trailing UUID is authoritative for lookups.
 */
export function listingSlug(title: string, id: string): string {
  const base = title
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((part) => part.length > 0)
    .join('-');
  return base ? `${base}-${id}` : id;
}

/**
 * The server stores features as a list of free-form tags (`"balcony"`,
 * `"air_conditioning"`, `"Pet friendly"`). Normalize each to the camelCase
 * key of {@link ListingFeatures}; tags without a known key are dropped because
 * the Features section translates by key (`features.<key>`).
 */
function mapFeatures(raw: unknown): ListingFeatures {
  const features: ListingFeatures = {};
  if (!Array.isArray(raw)) return features;
  for (const tag of raw) {
    if (typeof tag !== 'string') continue;
    const key = tag
      .trim()
      .toLowerCase()
      .replace(/[\s_-]+([a-z0-9])/g, (_match, ch: string) => ch.toUpperCase());
    if (FEATURE_KEYS.has(key)) {
      features[key as keyof ListingFeatures] = true;
    }
  }
  return features;
}

function mapPhotos(listingId: string, raw: unknown): ListingPhoto[] {
  if (!Array.isArray(raw)) return [];
  const photos: ListingPhoto[] = [];
  for (const url of raw) {
    if (typeof url !== 'string' || url.length === 0) continue;
    const order = photos.length;
    photos.push({
      id: `${listingId}-${order}`,
      url,
      thumbnailUrl: url,
      isPrimary: order === 0,
      order,
    });
  }
  return photos;
}

/**
 * The server formats `address` as `"<street>, <postal_code> <city>"`. Recover
 * the street + postal code when the string has exactly that tail; otherwise
 * leave them unset rather than guessing.
 */
function splitAddress(address: string, city: string): { street?: string; postalCode?: string } {
  const tail = ` ${city}`;
  const sep = address.lastIndexOf(', ');
  if (sep <= 0 || !address.endsWith(tail)) return {};
  const street = address.slice(0, sep).trim();
  const postalCode = address.slice(sep + 2, address.length - tail.length).trim();
  return {
    street: street || undefined,
    postalCode: postalCode || undefined,
  };
}

/**
 * Map a raw `GET /api/v1/listings/{id}` body to the client `ListingDetail`.
 *
 * Returns `null` when the body is not the flat wire shape (so callers can fall
 * back to their existing client-shape guard, or treat it as malformed).
 */
export function mapWireListingDetail(body: unknown): ListingDetail | null {
  if (!isRecord(body)) return null;
  const { id, title, city, country, address } = body;
  if (
    typeof id !== 'string' ||
    typeof title !== 'string' ||
    typeof city !== 'string' ||
    typeof country !== 'string' ||
    typeof address !== 'string'
  ) {
    return null;
  }

  const photos = mapPhotos(id, body.photos);
  const publishedAt = typeof body.published_at === 'string' ? body.published_at : '';
  const propertyType = typeof body.property_type === 'string' ? body.property_type : 'apartment';
  const transactionType =
    typeof body.transaction_type === 'string' ? body.transaction_type : 'sale';

  return {
    id,
    title,
    slug: listingSlug(title, id),
    propertyType: propertyType as PropertyType,
    transactionType: transactionType as TransactionType,
    // The detail endpoint only ever serves publicly visible (active) listings.
    status: 'active',
    price: optionalNumber(body.price) ?? 0,
    currency: typeof body.currency === 'string' ? body.currency : 'EUR',
    area: optionalNumber(body.area) ?? 0,
    rooms: optionalNumber(body.rooms),
    bathrooms: optionalNumber(body.bathrooms),
    floor: optionalNumber(body.floor),
    totalFloors: optionalNumber(body.total_floors),
    address: {
      ...splitAddress(address, city),
      city,
      country,
      latitude: optionalNumber(body.latitude),
      longitude: optionalNumber(body.longitude),
    },
    primaryPhoto: photos[0],
    isFeatured: false,
    createdAt: publishedAt,
    updatedAt: publishedAt,
    description: typeof body.description === 'string' ? body.description : '',
    features: mapFeatures(body.features),
    photos,
    // The detail DTO carries no agent block. Every consumer already treats
    // `agent` as possibly absent at runtime (`listing.agent ? … : null`), but
    // the shared type declares it required — hence the cast.
    agent: undefined as unknown as ListingAgent,
    viewCount: optionalNumber(body.view_count) ?? 0,
    favoriteCount: 0,
  };
}

/**
 * Realtor write APIs (UC-51).
 *
 * The reality-api-client doesn't yet expose listing CRUD mutations or the
 * realtor `me` profile endpoints, so this module wraps the corresponding
 * reality-server endpoints with thin fetch helpers. Replace with generated
 * hooks once the SDK is regenerated.
 */

import { getAuthHeader } from './auth-token';
import { getApiBase } from './env';

/**
 * Stable, locale-independent discriminator for a {@link RealtorApiError}.
 *
 * The `message` carried by the error is developer-facing (logs, tests) and
 * intentionally English. User-facing surfaces must translate off this `code`
 * instead of rendering `message` — see `useRealtorErrorMessage` in
 * `./realtor-error`. The one exception is a real server-provided message
 * (`serverMessage`), which the backend owns and localizes itself.
 */
export type RealtorApiErrorCode = 'network' | 'malformed' | 'http';

export class RealtorApiError extends Error {
  constructor(
    message: string,
    public readonly status: number,
    public readonly code: RealtorApiErrorCode = 'http',
    /**
     * The message the server returned in its JSON error body, when present.
     * Only set for `code === 'http'` responses that carried a `message` field;
     * `undefined` means the UI should fall back to a translated generic string.
     */
    public readonly serverMessage?: string
  ) {
    super(message);
    this.name = 'RealtorApiError';
  }
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  // Spread `init` first so caller-provided headers don't drop the defaults
  // below. The `headers` assignment always wins, and the caller's headers
  // (if any) are merged into it after the default `Content-Type`.
  //
  // `getAuthHeader()` attaches `Authorization: Bearer …` from the stored
  // form-login session (`auth-token.ts`). `credentials: 'include'` alone only
  // covers the OAuth/SSO cookie flow; email/password logins keep their JWT in
  // localStorage, so without this merge every authenticated realtor endpoint
  // (own profile, `my/listings` CRUD) was called anonymously and rejected for
  // form-login users. Mirrors the pattern already used in `auth-context.tsx`
  // and `auth-api.ts`. Caller headers are spread last so an explicit override
  // still wins.
  const { headers: callerHeaders, ...rest } = init;
  let response: Response;
  try {
    response = await fetch(`${getApiBase()}${path}`, {
      credentials: 'include',
      ...rest,
      headers: {
        'Content-Type': 'application/json',
        ...getAuthHeader(),
        ...(callerHeaders ?? {}),
      },
    });
  } catch {
    throw new RealtorApiError('Network error. Please try again.', 0, 'network');
  }
  if (!response.ok) {
    let serverMessage: string | undefined;
    try {
      const data = await response.json();
      if (typeof data?.message === 'string') serverMessage = data.message;
    } catch {
      // ignore non-JSON
    }
    // `message` stays developer-facing; the UI translates off `code` and only
    // shows `serverMessage` (backend-owned copy) when the server provided one.
    throw new RealtorApiError(
      serverMessage ?? `Request failed (${response.status})`,
      response.status,
      'http',
      serverMessage
    );
  }
  if (response.status === 204) return undefined as T;
  return parseJsonBody<T>(response);
}

/**
 * Validate + return the parsed 200 body.
 *
 * `request<T>` used to return `(await response.json()) as T` — an unchecked
 * cast that trusts the wire shape blindly. A malformed or partial 200 (an
 * upstream/proxy partial body, an HTML error page served with a 200, or a
 * `null`/primitive/array JSON body) is then handed back typed as `T`, so the
 * first property deref (`profile.name`, `res.listings.map`) throws deep in a
 * component with no hint that the API boundary was the culprit.
 *
 * Every endpoint this module wraps returns a JSON *object*, so the baseline
 * boundary invariant is "the body is a non-null, non-array object". Guarding it
 * here — the single point all helpers funnel through — mirrors the listing SSR
 * path's `parseListingDetail` guard: reject the bad shape at the edge with a
 * typed `RealtorApiError` instead of letting it crash downstream
 * (#2276 / #2281 / #2341 class).
 */
async function parseJsonBody<T>(response: Response): Promise<T> {
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    throw new RealtorApiError('Malformed response from server.', response.status, 'malformed');
  }
  if (!body || typeof body !== 'object' || Array.isArray(body)) {
    throw new RealtorApiError('Malformed response from server.', response.status, 'malformed');
  }
  return body as T;
}

/**
 * Coerce a list-response collection field to a real array.
 *
 * `parseJsonBody` guarantees the outer body is a non-null, non-array object, but
 * it is generic and cannot know which *fields* are supposed to be arrays. A
 * malformed 200 can still carry a wrong-typed collection (`{ listings: null }`,
 * `{ reviews: {} }`): truthy but not iterable, so the first `.length` / `.map`
 * in a consumer (`profile` page, `realtor/[id]`, agency listings) throws deep in
 * render with no hint the API boundary was the culprit. Coercing the field to
 * `[]` here degrades to the existing empty-state instead of crashing — the same
 * "coerce the wrong-typeable collection at the edge" stance as the listing SSR
 * path's `parseListingDetail` (`photos` → array-or-`[]`).
 */
function asArray<T>(value: unknown): T[] {
  return Array.isArray(value) ? (value as T[]) : [];
}

export interface RealtorProfile {
  id: string;
  name: string;
  email: string;
  phone?: string;
  title?: string;
  bio?: string;
  photoUrl?: string;
  specializations: string[];
  licenseNumber?: string;
}

export type UpdateRealtorProfileRequest = Partial<
  Pick<RealtorProfile, 'name' | 'phone' | 'title' | 'bio' | 'specializations' | 'licenseNumber'>
>;

/** Signed-in portal user (`GET/PUT /api/v1/users/me`), the source of name and email. */
interface PortalUserWire {
  id: string;
  email: string;
  name: string;
}

/**
 * reality-server keeps the realtor profile in `realtor_profiles` (snake_case,
 * wrapped as `{ profile }`) and the display name / email on the user record.
 * The account UI works with one flat camelCase object, so merge the two here.
 */
function toRealtorProfile(user: PortalUserWire, wire: PublicRealtorProfile): RealtorProfile {
  return {
    id: wire.id,
    name: user.name,
    email: user.email,
    phone: wire.phone ?? undefined,
    title: wire.tagline ?? undefined,
    bio: wire.bio ?? undefined,
    photoUrl: wire.photo_url ?? undefined,
    specializations: asArray<string>(wire.specializations),
    licenseNumber: wire.license_number ?? undefined,
  };
}

/**
 * Own realtor profile: `GET /api/v1/realtors/profile` joined with
 * `GET /api/v1/users/me`. Rejects with status 404 when the signed-in user has
 * no realtor profile yet.
 */
export async function getMyRealtorProfile(): Promise<RealtorProfile> {
  const [user, res] = await Promise.all([
    request<PortalUserWire>('/api/v1/users/me'),
    request<ProfileResponse>('/api/v1/realtors/profile'),
  ]);
  return toRealtorProfile(user, res.profile);
}

/**
 * Save the own realtor profile. The name lives on the user record
 * (`PUT /api/v1/users/me`); everything else goes to
 * `PUT /api/v1/realtors/profile`, falling back to `POST` when the user has no
 * profile row yet (the server answers the PUT with 404 in that case).
 */
export async function updateMyRealtorProfile(
  data: UpdateRealtorProfileRequest
): Promise<RealtorProfile> {
  const user =
    data.name !== undefined
      ? await request<PortalUserWire>('/api/v1/users/me', {
          method: 'PUT',
          body: JSON.stringify({ name: data.name }),
        })
      : await request<PortalUserWire>('/api/v1/users/me');
  const body = JSON.stringify({
    phone: data.phone,
    tagline: data.title,
    bio: data.bio,
    specializations: data.specializations,
    license_number: data.licenseNumber,
  });
  let res: ProfileResponse;
  try {
    res = await request<ProfileResponse>('/api/v1/realtors/profile', { method: 'PUT', body });
  } catch (err) {
    if (!(err instanceof RealtorApiError) || err.status !== 404) throw err;
    res = await request<ProfileResponse>('/api/v1/realtors/profile', { method: 'POST', body });
  }
  return toRealtorProfile(user, res.profile);
}

export interface ListingDraft {
  title: string;
  description: string;
  propertyType: 'apartment' | 'house' | 'land' | 'commercial' | 'other';
  transactionType: 'sale' | 'rent';
  price: number;
  currency: string;
  city: string;
  street?: string;
  postalCode?: string;
  country?: string;
  /**
   * Living/usable area in m². Serializes to the server's `sizeSqm` field
   * (`CreatePortalListingRequest.size_sqm`); sending the old `area` key made
   * the server ignore the measure and, combined with a missing `postalCode`,
   * 422'd the create (#3052).
   */
  sizeSqm?: number;
  rooms?: number;
  floor?: number;
  totalFloors?: number;
  /**
   * Owner-settable lifecycle status. Publishing (`active`) is moderation-gated
   * server-side: owners may only set the non-public lifecycle states
   * `draft` | `paused` | `sold` | `rented` | `archived` (the server returns 400
   * for anything else). Typed as `string` because the response can also surface
   * the moderated `active` state.
   */
  status?: string;
  isNegotiable?: boolean;
}

export interface ListingResponse extends ListingDraft {
  id: string;
  slug?: string | null;
  status: string;
  isNegotiable?: boolean;
  isPublished?: boolean;
  postalCode?: string;
  country?: string;
  floor?: number;
  totalFloors?: number;
  createdAt: string;
  updatedAt: string;
}

export function createListing(data: ListingDraft): Promise<ListingResponse> {
  // Create goes to the authenticated owner route (`portal_listings::create_listing`,
  // POST /api/v1/my/listings). `/api/v1/listings` is GET-only (public search),
  // so POSTing there returns 405 Method Not Allowed (#3039).
  return request<ListingResponse>('/api/v1/my/listings', {
    method: 'POST',
    body: JSON.stringify(data),
  });
}

export function getListing(id: string): Promise<ListingResponse> {
  return request<ListingResponse>(`/api/v1/listings/${encodeURIComponent(id)}`);
}

/** Get an owned listing for editing (includes drafts). Requires auth. */
export function getMyListing(id: string): Promise<ListingResponse> {
  return request<ListingResponse>(`/api/v1/my/listings/${encodeURIComponent(id)}`);
}

export function updateListing(id: string, data: Partial<ListingDraft>): Promise<ListingResponse> {
  return request<ListingResponse>(`/api/v1/my/listings/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    body: JSON.stringify(data),
  });
}

export interface RealtorAnalytics {
  totalListings: number;
  activeListings: number;
  totalViews: number;
  totalInquiries: number;
  conversionRate: number;
}

/**
 * Own listing statistics. reality-server has no per-period stats endpoint; the
 * all-time counters live on the realtor profile (`GET /api/v1/realtors/profile`).
 * Rejects with status 404 when the signed-in user has no realtor profile.
 */
export async function getMyRealtorAnalytics(): Promise<RealtorAnalytics> {
  const { profile } = await request<ProfileResponse>('/api/v1/realtors/profile');
  const totalViews = profile.total_views ?? 0;
  const totalInquiries = profile.total_inquiries ?? 0;
  return {
    totalListings: profile.total_listings ?? 0,
    activeListings: profile.active_listings ?? 0,
    totalViews,
    totalInquiries,
    conversionRate: totalViews > 0 ? totalInquiries / totalViews : 0,
  };
}

/**
 * One of the authenticated user's own portal listings.
 *
 * camelCase wire mirror of reality-server's `PortalListingResponse`
 * (`backend/servers/reality-server/src/routes/portal_listings.rs`). Note there
 * is no image field on this contract, and `price` / `sizeSqm` are Decimals that
 * can arrive as a number or a string depending on the serializer, so callers
 * must coerce before formatting.
 */
export interface MyListing {
  id: string;
  title: string;
  description?: string | null;
  propertyType: string;
  transactionType: string;
  price: number | string;
  currency: string;
  street: string;
  city: string;
  postalCode: string;
  country: string;
  sizeSqm?: number | string | null;
  rooms?: number | null;
  floor?: number | null;
  totalFloors?: number | null;
  status: string;
  isNegotiable: boolean;
  isPublished: boolean;
  slug?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface MyListingsResponse {
  listings: MyListing[];
  total: number;
}

/** Lists the authenticated caller's own listings (`GET /api/v1/my/listings`). */
export async function listMyListings(status?: string): Promise<MyListingsResponse> {
  const query = status ? `?status=${encodeURIComponent(status)}` : '';
  const res = await request<MyListingsResponse>(`/api/v1/my/listings${query}`);
  // `listings` is typed as present, but a partial/malformed 200 can carry a
  // wrong-typed value; coerce so consumers can `.map` / `.length` safely.
  return { ...res, listings: asArray<MyListing>(res.listings) };
}

/**
 * A single realtor review.
 *
 * snake_case wire mirror of reality-server's `RealtorReview`
 * (`backend/servers/reality-server/src/routes/agent_reviews.rs`) — this
 * endpoint is not camelCased, unlike the rest of realtor-api, so the fields are
 * kept as-is.
 */
export interface RealtorReview {
  id: string;
  realtor_id: string;
  reviewer_user_id: string;
  reviewer_name: string;
  rating: number;
  body?: string | null;
  verified_buyer: boolean;
  created_at: string;
  updated_at: string;
}

export interface RealtorReviewsResponse {
  reviews: RealtorReview[];
  total: number;
  avg_rating?: number | null;
}

/** Lists reviews for a realtor (`GET /api/v1/realtors/{id}/reviews`). */
export async function getRealtorReviews(
  realtorId: string,
  limit = 20
): Promise<RealtorReviewsResponse> {
  const res = await request<RealtorReviewsResponse>(
    `/api/v1/realtors/${encodeURIComponent(realtorId)}/reviews?limit=${limit}`
  );
  // `reviews` is typed as present, but a partial/malformed 200 can carry a
  // wrong-typed value; coerce so consumers can `.map` / `.length` safely.
  return { ...res, reviews: asArray<RealtorReview>(res.reviews) };
}

/**
 * Public realtor profile.
 *
 * snake_case wire mirror of reality-server's `RealtorProfile`
 * (`backend/crates/db/src/models/reality_portal.rs`, served by
 * `GET /api/v1/realtors/{user_id}/profile` → `ProfileResponse { profile }`).
 * This endpoint is NOT camelCased, so the fields are kept as-is.
 *
 * Note the server intentionally does not expose a display name on this
 * contract (the public profile is sourced from `realtor_profiles` only, not
 * joined to the user record), so the UI falls back to the tagline / a generic
 * label rather than fabricating one. Contact fields are gated server-side-ish
 * via `show_phone` / `show_email`; the UI honours those flags.
 */
export interface PublicRealtorProfile {
  id: string;
  user_id: string;
  photo_url?: string | null;
  bio?: string | null;
  tagline?: string | null;
  specializations?: string[] | null;
  experience_years?: number | null;
  languages?: string[] | null;
  license_number?: string | null;
  license_verified_at?: string | null;
  certifications?: string[] | null;
  phone?: string | null;
  whatsapp?: string | null;
  email_public?: string | null;
  linkedin_url?: string | null;
  facebook_url?: string | null;
  instagram_url?: string | null;
  show_phone: boolean;
  show_email: boolean;
  accept_inquiries: boolean;
  total_listings: number;
  active_listings: number;
  total_views: number;
  total_inquiries: number;
  avg_response_time_hours?: number | null;
  created_at: string;
  updated_at: string;
}

interface ProfileResponse {
  profile: PublicRealtorProfile;
}

/**
 * Fetch a realtor's public profile by user id
 * (`GET /api/v1/realtors/{id}/profile`).
 *
 * Throws `RealtorApiError` with `status === 404` when no profile exists for
 * the id, which callers map to a not-found state (never a fabricated profile).
 */
export async function getRealtorPublicProfile(realtorId: string): Promise<PublicRealtorProfile> {
  const res = await request<ProfileResponse>(
    `/api/v1/realtors/${encodeURIComponent(realtorId)}/profile`
  );
  return res.profile;
}

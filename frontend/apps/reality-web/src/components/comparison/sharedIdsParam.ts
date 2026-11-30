/**
 * Shared-comparison `?ids=` query-parameter normalizer.
 *
 * Next.js App Router types every `searchParams` value as
 * `string | string[] | undefined`: a single query parameter arrives as a
 * `string`, a repeated one (`?ids=a&ids=b`) as a `string[]`, and an absent one
 * as `undefined`. The compare page used to assert the shape as
 * `{ ids?: string }` — an unvalidated cast — and call `params.ids?.split(',')`
 * straight on it. A crafted or duplicated `ids` param therefore delivered an
 * array, `.split` does not exist on `string[]`, and the server component threw
 * `TypeError: params.ids.split is not a function`, crashing the whole
 * `/compare` route with a 500.
 *
 * `parseSharedIdsParam` narrows the raw value at the boundary instead of
 * trusting the cast: an array is folded into the same comma-joined form a
 * single value uses, the result is split on the `,` delimiter, and empty
 * segments are dropped. An `undefined`/empty value yields `[]`.
 *
 * It then **allow-lists** every surviving segment to the listing-id shape
 * before returning it. The `?ids=` value is fully attacker-controlled, and the
 * shared-comparison loader (`ComparisonUrlHandler`) interpolates each id
 * straight into a reality-server request path (`/api/v1/listings/${id}`). A
 * segment is only a listing id — `ListingSummary.id` is a UUID, which is the
 * authoritative detail-lookup identifier and the only value `generateShareUrl`
 * ever puts in the link — so any segment that is not a well-formed UUID
 * (`../../admin`, an absolute `http://…` URL, a `uuid?admin=1` query-injection,
 * a stray slug, …) is dropped here rather than forwarded. This closes the
 * open-redirect / SSRF / path-traversal vector: a crafted `/compare?ids=`
 * cannot steer the loader's fetch off the canonical listings endpoint, and a
 * malformed segment never reaches the URL at all.
 */

/**
 * Canonical UUID shape, anchored to the whole segment so a value that merely
 * *contains* a UUID (e.g. `../<uuid>`, `<uuid>/../x`, `<uuid>?admin=1`) is
 * rejected, not matched. Mirrors the UUID guard used elsewhere in reality-web
 * (`report/page.tsx`), tightened with `^…$` anchors.
 */
const LISTING_ID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** True when `id` is a well-formed listing id (UUID) safe to use in a path. */
export function isValidSharedListingId(id: string): boolean {
  return LISTING_ID_RE.test(id);
}

export function parseSharedIdsParam(raw: string | string[] | undefined): string[] {
  if (raw === undefined) {
    return [];
  }
  const joined = Array.isArray(raw) ? raw.join(',') : raw;
  return joined.split(',').filter(Boolean).filter(isValidSharedListingId);
}

/**
 * Listing Detail Page
 *
 * Property detail page with SSR (Epic 44, Story 44.3).
 *
 * C2 (Phase 6): fetch cache is tenant-keyed via `tags` so a
 * `revalidateTag('host:<host>:listing:<slug>')` call only busts the cache
 * for that tenant — not for other tenants serving the same slug.
 */

import type { ListingDetail } from '@ppt/reality-api-client';
import type { Metadata } from 'next';
import { headers } from 'next/headers';
import { notFound } from 'next/navigation';
import { ListingDetailContent } from '@/components/listings';
import { getResolvedLayout } from '@/lib/layout';
import { resolveApiBase } from '@/lib/server-api-base';
import { buildListingJsonLd } from './jsonLd';
import { parseListingDetail } from './listingSchema';
import { buildListingMetadata } from './metadata';

interface PageProps {
  params: Promise<{ locale: string; slug: string }>;
}

/**
 * Resolve the inbound host from the `x-tenant-host` header set by middleware.
 * Falls back to the `host` header, then to the empty string (build time).
 */
async function resolveHost(): Promise<string> {
  try {
    const h = await headers();
    return h.get('x-tenant-host') || h.get('host') || '';
  } catch {
    // Outside a request scope (generateStaticParams / build time).
    return '';
  }
}

/** reality-server answered with a retryable failure (5xx / 429). */
class UpstreamListingError extends Error {
  constructor(status: number) {
    super(`Listing API unavailable (status ${status})`);
    this.name = 'UpstreamListingError';
  }
}

async function getListing(slug: string, host: string): Promise<ListingDetail | null> {
  // C2: include host in cache tags so per-tenant ISR invalidation works:
  //   revalidateTag('host:agency.example.com:listing:my-flat-slug')
  // busts only that tenant's cached entry.
  const tags = host
    ? [`host:${host}:listings`, `host:${host}:listing:${slug}`]
    : ['listings', `listing:${slug}`];
  const apiBase = resolveApiBase(host);

  let response: Response;
  try {
    // `slug` is the (already URL-decoded) route param — encode it so `/`, `?`,
    // `#` or `..` in a crafted URL can't re-target the upstream request to a
    // different reality-server path.
    response = await fetch(`${apiBase}/api/v1/listings/${encodeURIComponent(slug)}`, {
      headers: host ? { Host: host } : {},
      next: { revalidate: 60, tags },
    });
  } catch {
    // Network failure (API unreachable / timeout) — an outage, not a 404.
    throw new UpstreamListingError(0);
  }

  // Only "this listing does not exist" may become a 404 page. A 5xx / 429 from
  // the API is an outage, not a missing listing: answering 404 for it tells
  // crawlers to de-index every live listing during a backend blip. Throw
  // instead so the route's error boundary renders with a 5xx status.
  if (response.status >= 500 || response.status === 429) {
    throw new UpstreamListingError(response.status);
  }
  if (!response.ok) return null;

  try {
    // A 200 does not guarantee a well-formed body. `parseListingDetail` maps
    // reality-server's flat wire DTO into the client `ListingDetail`, validates
    // the required shape once and coerces `features`/`photos` — a bad body
    // falls back to `notFound()` (404), and a good one is guaranteed-shape for
    // every consumer downstream (metadata, JSON-LD, ListingDetailContent).
    const body: unknown = await response.json();
    return parseListingDetail(body);
  } catch {
    return null;
  }
}

export async function generateMetadata({ params }: PageProps): Promise<Metadata> {
  const { locale, slug } = await params;
  const host = await resolveHost();
  const listing = await getListing(slug, host);

  return buildListingMetadata(listing, locale);
}

export default async function ListingDetailPage({ params }: PageProps) {
  const { slug } = await params;
  const host = await resolveHost();
  const [listing, layout] = await Promise.all([getListing(slug, host), getResolvedLayout(host)]);

  // A missing / malformed listing must emit a real HTTP 404, not a 200 with
  // "not found" markup: this is a public, SEO-indexed portal, and a soft-404
  // (200 body) lets crawlers index dead listings. `notFound()` renders the
  // locale-aware `app/[locale]/not-found.tsx` with a 404 status. `notFound()`
  // returns `never`, so `listing` is non-null below (#2341).
  if (!listing) {
    notFound();
  }

  // JSON-LD structured data. `listing` is a guaranteed-shape `ListingDetail`
  // (normalized by `parseListingDetail` in `getListing`), so `buildListingJsonLd`
  // can dereference required fields directly.
  const jsonLd = buildListingJsonLd(listing);

  return <ListingDetailContent listing={listing} jsonLd={jsonLd} layout={layout} />;
}

import type { MetadataRoute } from 'next';
import { headers } from 'next/headers';
import { defaultLocale, locales } from '../i18n/config';
import { listingSlug } from '../lib/listing-wire';
import { resolveApiBase } from '../lib/server-api-base';

function siteUrl(): string {
  return process.env.NEXT_PUBLIC_SITE_URL || 'https://www.rlt.sk';
}

const PUBLIC_PATHS = [
  '',
  '/listings',
  '/listings?transactionType=sale',
  '/listings?transactionType=rent',
  '/sell',
  '/journal',
  '/help',
  '/contact',
  '/about',
  '/for-agents',
  '/careers',
  '/price-map',
  '/privacy',
  '/terms',
  '/cookies',
];

/**
 * Routing uses `localePrefix: 'as-needed'`, so only the default locale (`sk`)
 * is served unprefixed; every other locale carries a `/{locale}` prefix.
 */
function localePrefix(locale: string): string {
  return locale === defaultLocale ? '' : `/${locale}`;
}

/** Server-side page size cap of `GET /api/v1/listings` (`limit` is clamped to 100). */
const LISTING_PAGE_SIZE = 100;
/** Upper bound on pages walked per sitemap build (20 × 100 = 2000 listings). */
const MAX_LISTING_PAGES = 20;
/** Listing URLs are re-collected at most once an hour (Next data cache). */
const LISTING_REVALIDATE_SECONDS = 3600;

interface SitemapListing {
  slug: string;
  lastModified?: Date;
}

/** Inbound host (tenant-aware API resolution); empty outside a request scope. */
async function resolveHost(): Promise<string> {
  try {
    const h = await headers();
    return h.get('x-tenant-host') || h.get('host') || '';
  } catch {
    return '';
  }
}

/**
 * Collect the public listing detail slugs by paging `GET /api/v1/listings`.
 *
 * Bounded (`MAX_LISTING_PAGES`) and failure-tolerant: any network error, non-2xx
 * answer or malformed body stops the walk and returns what was collected so
 * far, so an API outage degrades the sitemap to the static entries instead of
 * failing the whole route.
 */
async function fetchListingEntries(): Promise<SitemapListing[]> {
  const host = await resolveHost();
  const apiBase = resolveApiBase(host || null);
  const entries: SitemapListing[] = [];
  const seen = new Set<string>();

  for (let page = 1; page <= MAX_LISTING_PAGES; page++) {
    let body: unknown;
    try {
      const response = await fetch(
        `${apiBase}/api/v1/listings?page=${page}&limit=${LISTING_PAGE_SIZE}&sort=date_desc`,
        {
          headers: host ? { Host: host } : {},
          next: { revalidate: LISTING_REVALIDATE_SECONDS },
        }
      );
      if (!response.ok) break;
      body = await response.json();
    } catch {
      break;
    }

    const rows = (body as { listings?: unknown } | null)?.listings;
    if (!Array.isArray(rows) || rows.length === 0) break;

    for (const row of rows) {
      if (!row || typeof row !== 'object') continue;
      const { id, title, slug, published_at } = row as Record<string, unknown>;
      if (typeof id !== 'string' || !id) continue;
      // Prefer the server-provided slug; otherwise derive it with the same rule
      // the detail mapper uses (`listingSlug`).
      const resolved =
        typeof slug === 'string' && slug
          ? slug
          : listingSlug(typeof title === 'string' ? title : '', id);
      if (seen.has(resolved)) continue;
      seen.add(resolved);
      const published = typeof published_at === 'string' ? new Date(published_at) : undefined;
      entries.push({
        slug: resolved,
        lastModified: published && !Number.isNaN(published.getTime()) ? published : undefined,
      });
    }

    const total = (body as { total?: unknown }).total;
    if (rows.length < LISTING_PAGE_SIZE) break;
    if (typeof total === 'number' && page * LISTING_PAGE_SIZE >= total) break;
  }

  return entries;
}

export default async function sitemap(): Promise<MetadataRoute.Sitemap> {
  const base = siteUrl();
  const now = new Date();

  const staticEntries: MetadataRoute.Sitemap = PUBLIC_PATHS.flatMap((path) =>
    locales.map((locale) => {
      return {
        url: `${base}${localePrefix(locale)}${path}`,
        lastModified: now,
        changeFrequency: path === '' ? ('daily' as const) : ('weekly' as const),
        priority: path === '' ? 1 : 0.6,
        alternates: {
          languages: Object.fromEntries(
            locales.map((alt) => [alt, `${base}${localePrefix(alt)}${path}`])
          ),
        },
      };
    })
  );

  const listings = await fetchListingEntries();
  const listingEntries: MetadataRoute.Sitemap = listings.flatMap((listing) => {
    const path = `/listings/${encodeURIComponent(listing.slug)}`;
    return locales.map((locale) => ({
      url: `${base}${localePrefix(locale)}${path}`,
      lastModified: listing.lastModified ?? now,
      changeFrequency: 'daily' as const,
      priority: 0.8,
      alternates: {
        languages: Object.fromEntries(
          locales.map((alt) => [alt, `${base}${localePrefix(alt)}${path}`])
        ),
      },
    }));
  });

  return [...staticEntries, ...listingEntries];
}

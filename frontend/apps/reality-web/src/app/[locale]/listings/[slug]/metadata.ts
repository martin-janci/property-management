/**
 * Listing detail metadata helpers.
 *
 * Kept in a standalone module (no component / next-intl imports) so the
 * defensive metadata logic can be unit-tested in isolation.
 */

import type { ListingDetail } from '@ppt/reality-api-client';
import type { Metadata } from 'next';
import { defaultLocale, locales } from '@/i18n/config';

/** Metadata used when the listing can't be resolved or is malformed. */
export const FALLBACK_METADATA: Metadata = {
  title: 'Listing Not Found - Reality Portal',
  // Never index the not-found shell, and don't inherit the listings index
  // canonical from the parent layout.
  robots: { index: false, follow: true },
  alternates: { canonical: null },
};

/**
 * Build listing metadata.
 *
 * `getListing` normalizes the raw 200 body through `parseListingDetail`, so a
 * malformed / partial body has already become `null` here and the required
 * fields (`title`, `address.city`) are guaranteed present on a non-null
 * listing — the required-field / wrong-shape defense lives at that single
 * boundary. Fall back to safe default metadata only when the listing is absent;
 * still guard the genuinely optional `description` / `primaryPhoto`, which the
 * normalizer does not require.
 */
/** `localePrefix: 'as-needed'` — only non-default locales carry a prefix. */
function localePrefix(locale: string): string {
  return locale === defaultLocale ? '' : `/${locale}`;
}

export function buildListingMetadata(listing: ListingDetail | null, locale?: string): Metadata {
  if (!listing) {
    return FALLBACK_METADATA;
  }

  const title = `${listing.title} - ${listing.address.city} | Reality Portal`;
  const description =
    typeof listing.description === 'string' && listing.description.length > 0
      ? listing.description.slice(0, 160)
      : undefined;
  const images = typeof listing.primaryPhoto?.url === 'string' ? [listing.primaryPhoto.url] : [];

  // Self-referencing canonical. Without it the page INHERITS
  // `alternates.canonical = /listings` from `listings/layout.tsx`
  // (`pageMetadata('listings')`; Next merges metadata shallowly, so an unset
  // `alternates` falls through from the parent segment) — every listing detail
  // page then declared itself a duplicate of the search index. It also
  // collapses the many URLs one listing answers on (`<any-title>-<uuid>`, bare
  // `<uuid>`) onto the canonical slug.
  const path = `/listings/${encodeURIComponent(listing.slug)}`;
  const activeLocale = locale && (locales as readonly string[]).includes(locale) ? locale : null;

  return {
    title,
    description,
    alternates: {
      canonical: `${localePrefix(activeLocale ?? defaultLocale)}${path}`,
      languages: Object.fromEntries(locales.map((alt) => [alt, `${localePrefix(alt)}${path}`])),
    },
    openGraph: {
      title,
      description,
      type: 'website',
      images,
    },
  };
}

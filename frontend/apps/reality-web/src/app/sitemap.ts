import type { MetadataRoute } from 'next';
import { defaultLocale, locales } from '../i18n/config';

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

export default function sitemap(): MetadataRoute.Sitemap {
  const base = siteUrl();
  const now = new Date();

  return PUBLIC_PATHS.flatMap((path) =>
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
}

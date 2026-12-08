import { describe, expect, it } from 'vitest';
import sitemap from './sitemap';

describe('sitemap locale prefixes', () => {
  it('serves the default locale (sk) unprefixed and prefixes en', () => {
    const urls = sitemap().map((entry) => entry.url);
    const base = process.env.NEXT_PUBLIC_SITE_URL || 'https://www.rlt.sk';
    expect(urls).toContain(`${base}/listings`);
    expect(urls).toContain(`${base}/en/listings`);
    expect(urls).not.toContain(`${base}/sk/listings`);
  });

  it('alternates map sk to the unprefixed URL', () => {
    const home = sitemap()[0];
    const languages = home.alternates?.languages as Record<string, string>;
    const base = process.env.NEXT_PUBLIC_SITE_URL || 'https://www.rlt.sk';
    expect(languages.sk).toBe(base);
    expect(languages.en).toBe(`${base}/en`);
  });
});

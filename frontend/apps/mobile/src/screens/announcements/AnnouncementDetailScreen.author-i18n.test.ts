/**
 * AnnouncementDetailScreen — author-line interpolation regression test
 * (code-review-mobile-rn-announcements-i18n).
 *
 * The detail screen renders the author via
 *   t('announcements.by', { author: announcement.author_name })
 * but every locale defined `announcements.by` with a SINGLE-brace token
 * ("By {author}") instead of the i18next default double-brace token
 * ("By {{author}}"). i18next's default interpolation only substitutes
 * `{{ }}` tokens, so the single-brace variant rendered the literal
 * "By {author}" and the author name never appeared.
 *
 * (The list screen's sibling key `announcements.byLine` was already correct —
 * it used `{{author}}` — which is why only the detail screen was affected.)
 *
 * This suite exercises a REAL i18next instance (the repo's global
 * `react-i18next` mock in `src/test/setup.ts` only mocks `react-i18next`, not
 * the `i18next` core) configured exactly like `src/i18n/index.ts`
 * (`escapeValue: false`), so it proves the key actually interpolates the
 * author for every shipped locale.
 */

import i18next, { type i18n as I18nInstance } from 'i18next';
import cs from '../../locales/cs.json';
import de from '../../locales/de.json';
import en from '../../locales/en.json';
import hu from '../../locales/hu.json';
import pl from '../../locales/pl.json';
import sk from '../../locales/sk.json';

const LOCALES: Record<string, { translation: typeof en }> = {
  en: { translation: en },
  sk: { translation: sk },
  cs: { translation: cs },
  de: { translation: de },
  hu: { translation: hu },
  pl: { translation: pl },
};

function makeInstance(lng: string): I18nInstance {
  const instance = i18next.createInstance();
  // Mirrors src/i18n/index.ts init (sans the RN language detector). With
  // inline resources and no async backend/detector, init resolves
  // synchronously, so `t` is usable immediately after this call.
  instance.init({
    resources: LOCALES,
    lng,
    fallbackLng: 'en',
    interpolation: { escapeValue: false },
  });
  return instance;
}

describe('announcements.by interpolates the author for every locale', () => {
  const AUTHOR = 'Jane Doe';

  for (const lng of Object.keys(LOCALES)) {
    it(`[${lng}] substitutes {{author}} and leaves no literal token`, () => {
      const t = makeInstance(lng).getFixedT(lng);
      const rendered = t('announcements.by', { author: AUTHOR });

      // The author value must appear in the rendered string.
      expect(rendered).toContain(AUTHOR);
      // No un-interpolated brace token may remain (single OR double brace).
      expect(rendered).not.toMatch(/\{\{?\s*author\s*\}?\}/);
    });
  }
});

describe('announcements.by uses the i18next double-brace token in every locale', () => {
  for (const [lng, { translation }] of Object.entries(LOCALES)) {
    it(`[${lng}] defines announcements.by with {{author}}`, () => {
      const value = translation.announcements.by;
      expect(typeof value).toBe('string');
      expect(value).toContain('{{author}}');
      // Guard against the single-brace regression specifically.
      expect(value).not.toMatch(/(?<!\{)\{author\}(?!\})/);
    });
  }
});

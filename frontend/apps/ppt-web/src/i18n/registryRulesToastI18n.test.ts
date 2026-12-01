/// <reference types="vitest/globals" />
/// <reference types="vite/client" />
/**
 * Registry Rules save-outcome toast i18n — full-trio translation guard.
 *
 * `features/registry/pages/RegistryRulesPage.tsx` surfaces the save outcome via
 * four toast keys under `registry.rules.toast.*`:
 *
 *   • saved / savedBody        — success toast title + body
 *   • saveFailed / saveFailedBody — failure toast title + body
 *
 * `registryRulesI18n.test.ts` guards the Rules page/form chrome
 * (`registry.rules.{page,error,info,form}.*`) but deliberately does NOT cover
 * the `rules.toast.*` group, and it only asserts non-emptiness — so an English
 * string copied verbatim into a locale that is meant to be fully translated
 * passes unnoticed.
 *
 * Per the project's i18n design (see `registryActionsI18n.test.ts`), en/sk/cs
 * are the fully-translated trio kept in leaf parity; de/pl/hu are intentionally
 * partial and fall back to `en` at the leaf level. This locks the four
 * `rules.toast.*` keys into that full trio and, for the two non-English members
 * (sk, cs), asserts each value is actually localized rather than a verbatim
 * copy of the English string — the exact regression where cs shipped the raw
 * English save-toast copy.
 */
import cs from '../../messages/cs.json';
import en from '../../messages/en.json';
import sk from '../../messages/sk.json';

type Json = Record<string, unknown>;

/** Leaf keys the Rules save handler reads, relative to `registry.rules.toast`. */
const TOAST_KEYS = ['saved', 'savedBody', 'saveFailed', 'saveFailedBody'] as const;

const toastLeaf = (bundle: Json, key: string): unknown => {
  const registry = bundle.registry as Json | undefined;
  const rules = registry?.rules as Json | undefined;
  const toast = rules?.toast as Json | undefined;
  return toast?.[key];
};

const isNonEmptyString = (v: unknown): boolean => typeof v === 'string' && v.trim() !== '';

describe('registry rules save-toast i18n (en/sk/cs full trio)', () => {
  const FULL_TRIO: Record<string, Json> = { en, sk, cs };

  for (const [lang, bundle] of Object.entries(FULL_TRIO)) {
    it(`${lang} has every registry.rules.toast key as a non-empty string`, () => {
      const missing = TOAST_KEYS.filter((k) => !isNonEmptyString(toastLeaf(bundle, k)));
      expect(missing, `${lang}: missing/empty registry.rules.toast keys`).toEqual([]);
    });
  }

  for (const [lang, bundle] of Object.entries({ sk, cs })) {
    it(`${lang} localizes every registry.rules.toast key (not a verbatim English copy)`, () => {
      const copied = TOAST_KEYS.filter((k) => toastLeaf(bundle, k) === toastLeaf(en, k));
      expect(copied, `${lang}: registry.rules.toast keys left as verbatim English copies`).toEqual(
        []
      );
    });
  }

  it('RegistryRulesPage.tsx references every guarded rules.toast key', () => {
    const sources = import.meta.glob('../features/registry/pages/RegistryRulesPage.tsx', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>;
    const src = Object.values(sources)[0];
    expect(src, 'RegistryRulesPage.tsx not found').toBeTruthy();

    for (const k of TOAST_KEYS) {
      expect(src, `RegistryRulesPage.tsx no longer reads registry.rules.toast.${k}`).toContain(
        `registry.rules.toast.${k}`
      );
    }
  });
});

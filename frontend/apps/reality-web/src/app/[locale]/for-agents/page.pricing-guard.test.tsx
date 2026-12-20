/**
 * Regression guard: the for-agents pricing cards must not crash when a plan's
 * `featuresKey` message is missing/misconfigured.
 *
 * next-intl `t.raw(...)` is typed `unknown` and resolves to a NON-array value
 * (e.g. `undefined`) for a missing message. The page used to cast the result
 * straight to `string[]` and call `.map(...)`, which throws during render. It
 * now guards with `Array.isArray(...)` and degrades to an empty bullet list.
 *
 * Before the guard this test throws ("Cannot read properties of undefined
 * (reading 'map')") while rendering and fails; after it, the pricing section
 * renders and the plan names are still shown.
 */

import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

// Override the global next-intl mock (src/test/setup.tsx) so `t` carries a
// `.raw` that mimics next-intl returning a NON-array for a plan-feature lookup
// (a misconfigured / missing catalog entry). Plain `t(key) => key` still backs
// every other label on the page.
vi.mock('next-intl', () => {
  const t = (key: string) => key;
  (t as unknown as { raw: (key: string) => unknown }).raw = () => undefined;
  return {
    useTranslations: () => t,
    useLocale: () => 'en',
    useMessages: () => ({}),
    NextIntlClientProvider: ({ children }: { children: React.ReactNode }) => children,
  };
});

// Isolate the page under test from the site chrome.
vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));
vi.mock('@/i18n', () => ({
  Link: ({ children }: { children: React.ReactNode }) => <span>{children}</span>,
}));

import ForAgentsPage from './page';

describe('for-agents pricing cards tolerate a non-array featuresKey message', () => {
  it('renders without crashing when t.raw(featuresKey) is not an array', () => {
    expect(() => render(<ForAgentsPage />)).not.toThrow();

    // The pricing map completed for every plan (names still render even though
    // each feature list fell back to empty).
    expect(screen.getByText('planStarterName')).toBeInTheDocument();
    expect(screen.getByText('planProName')).toBeInTheDocument();
    expect(screen.getByText('planAgencyName')).toBeInTheDocument();
  });
});

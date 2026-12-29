/**
 * ArticleDetailPage — load-error i18n regression.
 *
 * On a failed article load, `ArticleDetailPage` renders the `error` state in an
 * `role="alert"` box. The article-rejection branch picks translated copy
 * (`errors.articleNotFound` / `news.errors.loadFailed`), but the surrounding
 * `catch` previously surfaced `err.message` verbatim for ANY other failure —
 * a transport error ("Network Error"), or a JS TypeError raised while mapping a
 * malformed/partial 200 response (e.g. "Cannot read properties of null
 * (reading 'id')"). That raw, internal-English string leaked to the user in
 * every locale, which is exactly the class of bug `describeError` /
 * `errors.catalogue.*` exists to prevent.
 *
 * This test drives that path: the article GET resolves 200 with a null body, so
 * the snake_case→camelCase mapping throws a TypeError inside the `try`. It
 * asserts the rendered alert shows the translated `news.errors.loadFailed` key
 * and NOT a raw "Cannot read properties" / "TypeError" string.
 *
 * It FAILS on the pre-fix version (raw `err.message` shown) and passes once the
 * catch routes through `t()`.
 */
/// <reference types="vitest/globals" />
import { render, screen, waitFor } from '@testing-library/react';
import type { AxiosAdapter, AxiosResponse } from 'axios';
import type { ReactNode } from 'react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { OrganizationContext } from '../../../hooks';
import { configureApiClient, resetApiClient } from '../../../lib/api';
import { ArticleDetailPage } from './ArticleDetailPage';

const ORG_ID = 'org-1';
const ARTICLE_ID = 'article-1';

// ArticleDetailPage reads the current user for comment authorship.
vi.mock('../../../contexts', () => ({
  useAuth: () => ({ user: { id: 'u-1', firstName: 'Ann', lastName: 'Ng', email: 'a@n.g' } }),
}));

// Translations: return the key so a translated message is distinguishable from
// a raw error string in the assertion.
vi.mock('react-i18next', () => {
  const t = (key: string) => key;
  const i18n = { language: 'en' };
  return { useTranslation: () => ({ t, i18n }) };
});

/** Adapter that resolves every request 200 with a fixed body. */
function fixedAdapter(responseData: unknown): AxiosAdapter {
  return (config) => {
    const response: AxiosResponse = {
      data: responseData,
      status: 200,
      statusText: 'OK',
      headers: {},
      config,
    };
    return Promise.resolve(response);
  };
}

function renderWithProviders(ui: ReactNode) {
  return render(
    <OrganizationContext.Provider value={{ organizationId: ORG_ID }}>
      <MemoryRouter>{ui}</MemoryRouter>
    </OrganizationContext.Provider>
  );
}

describe('ArticleDetailPage — load error is translated, never a raw string', () => {
  beforeEach(() => {
    resetApiClient();
  });

  afterEach(() => {
    resetApiClient();
    vi.restoreAllMocks();
  });

  it('shows the translated loadFailed message when the response body breaks mapping', async () => {
    const instance = configureApiClient({ getToken: () => 't' });
    // A 200 with a null body: `articleData` resolves to null and the
    // snake_case→camelCase mapping throws a TypeError inside the try.
    instance.defaults.adapter = fixedAdapter(null);

    renderWithProviders(<ArticleDetailPage articleId={ARTICLE_ID} />);

    const alert = await waitFor(() => screen.getByRole('alert'));

    // The user-facing copy must be the translated key, not the raw JS error.
    expect(alert).toHaveTextContent('news.errors.loadFailed');
    expect(alert.textContent).not.toMatch(/cannot read propert/i);
    expect(alert.textContent).not.toMatch(/typeerror/i);
  });
});

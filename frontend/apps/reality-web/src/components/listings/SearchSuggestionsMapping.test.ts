/**
 * `GET /api/v1/listings/suggestions` returns `{ cities, popular_searches }`,
 * not a `SearchSuggestion[]`. Regression for the autocomplete reading the raw
 * object as an array (nothing rendered / `.map` on a non-array).
 */

import { mapSuggestionsResponse } from '@ppt/reality-api-client';
import { describe, expect, it } from 'vitest';

describe('mapSuggestionsResponse', () => {
  it('flattens cities and popular searches into SearchSuggestion[]', () => {
    expect(
      mapSuggestionsResponse({ cities: ['Košice'], popular_searches: ['Byty Bratislava'] })
    ).toEqual([
      { type: 'city', value: 'Košice', label: 'Košice' },
      { type: 'popular', value: 'Byty Bratislava', label: 'Byty Bratislava' },
    ]);
  });

  it('filters by the typed query (server ignores it), case-insensitively', () => {
    const result = mapSuggestionsResponse(
      { cities: ['Bratislava', 'Košice'], popular_searches: ['Byty Bratislava', 'Domy Žilina'] },
      'brat'
    );
    expect(result.map((s) => s.value)).toEqual(['Bratislava', 'Byty Bratislava']);
  });

  it('tolerates missing or malformed fields', () => {
    expect(mapSuggestionsResponse(undefined)).toEqual([]);
    expect(
      mapSuggestionsResponse({ cities: 'x' as unknown as string[], popular_searches: undefined })
    ).toEqual([]);
  });
});

/**
 * Regression tests for `/compare?ids=` query-parameter narrowing + validation.
 *
 * Bug 1 (`code-review-reality-web-comparison-unvalidated-cast`): the compare
 * server component typed `searchParams` as `{ ids?: string }` and called
 * `params.ids?.split(',')` on it. Next.js App Router actually types each
 * `searchParams` value as `string | string[] | undefined` — a repeated query
 * parameter (`?ids=a&ids=b`) arrives as a `string[]`. The `{ ids?: string }`
 * annotation was therefore an unvalidated cast, and `.split` does not exist on
 * an array, so a crafted/duplicated `ids` param threw
 * `TypeError: params.ids.split is not a function` and crashed the whole
 * `/compare` route with a 500.
 *
 * Bug 2 (`code-review-reality-web-compare-url-unvalidated-body`): even once the
 * shape was narrowed, each surviving segment was forwarded verbatim to
 * `ComparisonUrlHandler`, which interpolated it straight into a reality-server
 * request path (`/api/v1/listings/${id}`). The `?ids=` value is fully
 * attacker-controlled, so a crafted segment (`../../admin`, an absolute
 * `http://…` URL, a `<uuid>?admin=1` query-injection) could steer the loader's
 * fetch off the canonical endpoint — an open-redirect / SSRF / path-traversal
 * vector. `parseSharedIdsParam` now allow-lists every segment to the listing-id
 * (UUID) shape and drops anything else, so invalid input is rejected at the
 * boundary instead of silently forwarded into a URL.
 */
/// <reference types="vitest/globals" />

import { describe, expect, it } from 'vitest';

import { isValidSharedListingId, parseSharedIdsParam } from './sharedIdsParam';

// Well-formed listing ids (UUIDs) — the only shape `generateShareUrl` ever
// emits and the only one the endpoint looks up.
const A = '11111111-1111-4111-8111-111111111111';
const B = '22222222-2222-4222-8222-222222222222';
const C = '33333333-3333-4333-8333-333333333333';

describe('parseSharedIdsParam', () => {
  it('splits a single comma-joined string value', () => {
    expect(parseSharedIdsParam(`${A},${B},${C}`)).toEqual([A, B, C]);
  });

  it('returns a single id for a bare string', () => {
    expect(parseSharedIdsParam(A)).toEqual([A]);
  });

  it('returns [] for an undefined param', () => {
    expect(parseSharedIdsParam(undefined)).toEqual([]);
  });

  it('returns [] for an empty string', () => {
    expect(parseSharedIdsParam('')).toEqual([]);
  });

  it('drops empty segments from trailing/double commas', () => {
    expect(parseSharedIdsParam(`${A},,${B},`)).toEqual([A, B]);
  });

  // The regression bar: a repeated `?ids=a&ids=b` query param reaches the
  // server component as a `string[]`. The old unchecked cast called
  // `string[].split`, which throws. The narrowed helper must fold the array
  // into the same id list instead of throwing.
  it('normalizes a repeated (array) param without throwing', () => {
    expect(() => parseSharedIdsParam([A, B])).not.toThrow();
    expect(parseSharedIdsParam([A, B])).toEqual([A, B]);
  });

  it('flattens comma-joined segments inside an array param', () => {
    expect(parseSharedIdsParam([`${A},${B}`, C])).toEqual([A, B, C]);
  });

  it('drops empty segments from an array param', () => {
    expect(parseSharedIdsParam([A, '', B])).toEqual([A, B]);
  });

  // --- Allow-list validation (Bug 2): invalid input is REJECTED, not
  // forwarded into the loader's fetch URL. ---

  it('drops a non-UUID token instead of forwarding it', () => {
    // The old behaviour returned ['abc-123']; a non-UUID is now rejected so it
    // never reaches `/api/v1/listings/${id}`.
    expect(parseSharedIdsParam('abc-123')).toEqual([]);
  });

  it('rejects a path-traversal segment (SSRF / path escape)', () => {
    expect(parseSharedIdsParam('../../admin/secrets')).toEqual([]);
    expect(parseSharedIdsParam('..%2f..%2fadmin')).toEqual([]);
  });

  it('rejects an absolute-URL segment (open redirect / SSRF)', () => {
    expect(parseSharedIdsParam('https://evil.example.com/x')).toEqual([]);
    expect(parseSharedIdsParam('http://169.254.169.254/latest/meta-data')).toEqual([]);
  });

  it('rejects a query-injection segment that merely contains a UUID', () => {
    // A value that contains but is not exactly a UUID must not slip the anchors.
    expect(parseSharedIdsParam(`${A}?admin=1`)).toEqual([]);
    expect(parseSharedIdsParam(`../${A}`)).toEqual([]);
    expect(parseSharedIdsParam(`${A}/../x`)).toEqual([]);
  });

  it('keeps only the valid UUID, dropping malicious neighbours', () => {
    expect(parseSharedIdsParam(`${A},../../admin,${B},https://evil.example.com`)).toEqual([A, B]);
  });

  it('rejects malicious segments inside an array param too', () => {
    expect(parseSharedIdsParam([A, '../../admin', B])).toEqual([A, B]);
  });
});

describe('isValidSharedListingId', () => {
  it('accepts a well-formed UUID', () => {
    expect(isValidSharedListingId(A)).toBe(true);
  });

  it.each([
    'abc-123',
    '../../admin',
    'https://evil.example.com',
    `${A}?admin=1`,
    `../${A}`,
    `${A}/../x`,
    '',
    'not-a-uuid',
  ])('rejects %s', (value) => {
    expect(isValidSharedListingId(value)).toBe(false);
  });
});

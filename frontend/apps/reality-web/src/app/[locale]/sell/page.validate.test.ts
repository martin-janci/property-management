/**
 * Regression test for the sell-wizard step-4 price validator
 * (code-review-reality-web-sell-price-nan).
 *
 * Before the fix, the step-4 price check was
 *   if (price === '' || price === null) required;
 *   else if (Number(price) <= 0) positive;
 * It omitted the `Number.isNaN(...)` guard that the sibling area/rooms
 * validators carry, so a non-finite `NaN` price satisfied neither branch
 * (`NaN <= 0` is false) and wrongly passed the wizard step. These tests pin
 * the price validator to the same shape as area/rooms: a `NaN` value must be
 * rejected as a missing/required field. The `rejects a NaN price` case fails
 * on the pre-fix validator (no error is returned) and passes after it.
 *
 * `validateStep` is a pure function, so it is exercised directly — jsdom
 * sanitizes an invalid `<input type="number">` string to '' before it reaches
 * React state, so the NaN branch is not reachable through the rendered input.
 */

import { describe, expect, it } from 'vitest';
import { INITIAL_FORM_DATA, type SellFormData } from './_mock';
import { validateStep } from './page';

const identity = (k: string) => k;

function step4(price: SellFormData['price']) {
  return validateStep(4, { ...INITIAL_FORM_DATA, price }, identity);
}

describe('validateStep — step 4 price', () => {
  it('rejects a NaN price (aligns with the area/rooms validators)', () => {
    // `Number('abc')` is how an unparseable numeric value reaches the form.
    const errors = step4(Number('abc'));
    expect(errors.price).toBe('priceRequired');
  });

  it('rejects an empty price as required', () => {
    expect(step4('').price).toBe('priceRequired');
  });

  it('rejects a non-positive price', () => {
    expect(step4(0).price).toBe('pricePositive');
    expect(step4(-5).price).toBe('pricePositive');
  });

  it('accepts a valid positive price', () => {
    expect(step4(120000).price).toBeUndefined();
  });
});

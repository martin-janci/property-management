/// <reference types="vitest/globals" />
/**
 * Regression: PolicyForm numeric coercion.
 *
 * Bug: PolicyForm.handleChange coerced `<input type="number">` values with a
 * bare `Number(value)`. That silently yields non-finite results that were then
 * stored in the policy payload and submitted:
 *   - Number("abc")   === NaN       (NaN propagated into the API body)
 *   - Number("1e400") === Infinity  (Infinity passes the `> 0` validation)
 *   - Number("")      === 0         (empty coerced to 0, no guard)
 *
 * Fix: route numeric inputs through `coerceNumericInput`, which returns a finite
 * number only (falling back to 0) so NaN/Infinity never reach the submit payload.
 */

import { describe, expect, it } from 'vitest';
import { coerceNumericInput } from './coerceNumericInput';

describe('coerceNumericInput', () => {
  it('passes finite numeric strings through', () => {
    expect(coerceNumericInput('12.5')).toBe(12.5);
    expect(coerceNumericInput('100000')).toBe(100000);
    expect(coerceNumericInput('0')).toBe(0);
    expect(coerceNumericInput('-5')).toBe(-5);
    expect(coerceNumericInput('1e5')).toBe(100000);
  });

  it('coerces empty / whitespace input to 0 (never undefined/NaN)', () => {
    expect(coerceNumericInput('')).toBe(0);
    expect(coerceNumericInput('   ')).toBe(0);
  });

  it('guards NaN — non-numeric input never leaks into the payload', () => {
    const result = coerceNumericInput('abc');
    expect(Number.isNaN(result)).toBe(false);
    expect(result).toBe(0);
  });

  it('guards Infinity — overflow does not slip past the > 0 validation', () => {
    const result = coerceNumericInput('1e400');
    expect(Number.isFinite(result)).toBe(true);
    expect(result).toBe(0);
  });
});

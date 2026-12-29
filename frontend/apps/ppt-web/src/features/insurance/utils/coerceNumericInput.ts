/**
 * Safely coerce a raw `<input type="number">` string value into a finite number.
 *
 * `Number(value)` on its own is unsafe for form payloads: `Number("abc")` is
 * `NaN` and `Number("1e400")` is `Infinity`, both of which would otherwise be
 * stored in state and submitted to the API silently (Infinity even slips past a
 * `value > 0` validation). This guard falls back to `0` for any non-finite
 * result (including empty / whitespace input), guaranteeing a finite number.
 */
export function coerceNumericInput(value: string): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

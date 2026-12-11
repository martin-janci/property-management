/**
 * jest-dom matcher augmentation for Vitest 5.
 *
 * `@testing-library/jest-dom/vitest` ships an augmentation that declares
 * `interface Assertion<T = any>` (single type parameter). Vitest 5 changed its
 * own `Assertion` to `Assertion<R, T>` (two required type parameters), so the
 * shipped augmentation no longer has an identical parameter list and — under
 * `skipLibCheck` — is silently dropped, leaving `toBeInTheDocument()` et al.
 * off the assertion type. This local augmentation restores the matchers with
 * the correct arity (R = return type, T = subject element type).
 */
import type { TestingLibraryMatchers } from '@testing-library/jest-dom/matchers';

declare module 'vitest' {
  interface Assertion<R = void, T = unknown> extends TestingLibraryMatchers<T, R> {}
  interface AsymmetricMatchersContaining extends TestingLibraryMatchers<unknown, unknown> {}
}

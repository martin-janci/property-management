/// <reference types="vitest/globals" />
/**
 * DocumentSearch debounce-timer cleanup regression test.
 *
 * The search box debounces `setDebouncedQuery` behind a 300ms `setTimeout`.
 * That timer id must be cleared when the component unmounts; otherwise a
 * keystroke within the debounce window leaves a pending timer that fires
 * `setDebouncedQuery` on an unmounted component — a leaked timer /
 * setState-after-unmount that this test locks out.
 *
 * Before the fix the debounce timer lived in a `useMemo` closure variable with
 * no unmount cleanup, so the pending timer was never cleared on unmount and
 * this assertion fails.
 */

import { fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DocumentSearch } from './DocumentSearch';

const useDocumentSearchMock = vi.fn();

vi.mock('@ppt/api-client', () => ({
  DOCUMENT_CATEGORIES: [],
  useDocumentSearch: (...args: unknown[]) => useDocumentSearchMock(...args),
}));

describe('DocumentSearch debounce timer cleanup', () => {
  beforeEach(() => {
    useDocumentSearchMock.mockReset();
    useDocumentSearchMock.mockReturnValue({ data: undefined, isLoading: false, error: null });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('clears the pending 300ms debounce timer on unmount', () => {
    const setTimeoutSpy = vi.spyOn(globalThis, 'setTimeout');
    const clearTimeoutSpy = vi.spyOn(globalThis, 'clearTimeout');

    const { container, unmount } = render(<DocumentSearch organizationId="org-1" />);

    // Typing schedules the debounced query update behind a 300ms timer.
    const input = container.querySelector('input.search-input') as HTMLInputElement;
    expect(input).not.toBeNull();
    fireEvent.change(input, { target: { value: 'invoice' } });

    // Identify the debounce timer by its 300ms delay and capture its id.
    const debounceCallIndex = setTimeoutSpy.mock.calls.findIndex((call) => call[1] === 300);
    expect(debounceCallIndex).toBeGreaterThanOrEqual(0);
    const timerId = setTimeoutSpy.mock.results[debounceCallIndex]?.value;
    expect(timerId).toBeDefined();

    // Reset history so only the unmount-time clear is observed, then unmount:
    // the cleanup must clear exactly that pending timer.
    clearTimeoutSpy.mockClear();
    unmount();

    expect(clearTimeoutSpy).toHaveBeenCalledWith(timerId);
  });
});

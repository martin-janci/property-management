/// <reference types="vitest/globals" />
/**
 * NotificationBell error-branch regression (code-review: bell-no-error-branch).
 *
 * `useUnreadNotificationCount` is a polled TanStack query. On any error (401,
 * network failure, response-schema drift) its `data` is `undefined`. The bell
 * used to default that to `0` (`const { data: unread = 0 }`), so an error state
 * rendered *identically* to a genuine "0 unread / all caught up" bell: no
 * badge, and an accessible name of just "Notifications". That silently tells a
 * manager they have nothing waiting when in truth the count is unknown.
 *
 * These tests pin the three states apart:
 *   - error      -> a distinct, non-numeric error marker + an "unavailable"
 *                   accessible name (NOT the caught-up name).
 *   - genuine 0  -> no badge, "Notifications" accessible name.
 *   - positive n -> numeric count badge + "{{n}} unread" accessible name.
 *
 * The error case fails on the pre-fix component (which renders no badge and the
 * plain caught-up name on error) and passes once the error branch is handled.
 */
import { render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotificationBell } from './NotificationBell';

// The bell's only dependency on the API layer is this one polled hook; mock it
// so each test can drive the hook into a specific state.
const useUnreadNotificationCount = vi.fn();
vi.mock('@ppt/api-client', () => ({
  useUnreadNotificationCount: () => useUnreadNotificationCount(),
}));

function renderBell() {
  return render(
    <MemoryRouter>
      <NotificationBell />
    </MemoryRouter>
  );
}

/** The bell's single anchor, whose accessible name carries the unread hint. */
function bellLabel(): string {
  return screen.getByRole('link').getAttribute('aria-label') ?? '';
}

describe('NotificationBell', () => {
  beforeEach(() => {
    useUnreadNotificationCount.mockReset();
  });

  it('does not imply "0 unread" when the unread-count query errors', () => {
    useUnreadNotificationCount.mockReturnValue({ data: undefined, isError: true });
    const { container } = renderBell();

    // A distinct error marker is shown — NOT the numeric count badge, and NOT
    // nothing (the pre-fix bug collapsed the error state into the caught-up
    // state, which renders no badge at all).
    const errorBadge = container.querySelector('.shell-bell__badge--error');
    expect(errorBadge).not.toBeNull();

    // No plain numeric count badge in the error state.
    expect(container.querySelector('.shell-bell__badge:not(.shell-bell__badge--error)')).toBeNull();

    // The accessible name must communicate the error/unknown state rather than
    // the plain caught-up "Notifications" title that a genuine 0-unread bell
    // uses — otherwise an error reads as "all caught up".
    const label = bellLabel();
    expect(label).not.toMatch(/^notifications$/i);
    expect(label.toLowerCase()).toContain('unavailable');
  });

  it('shows no badge and the plain title for a genuine 0 unread count', () => {
    useUnreadNotificationCount.mockReturnValue({ data: 0, isError: false });
    const { container } = renderBell();

    expect(container.querySelector('.shell-bell__badge')).toBeNull();
    expect(bellLabel()).toMatch(/^notifications$/i);
  });

  it('shows the numeric count badge and an unread label for a positive count', () => {
    useUnreadNotificationCount.mockReturnValue({ data: 5, isError: false });
    const { container } = renderBell();

    const badge = container.querySelector('.shell-bell__badge:not(.shell-bell__badge--error)');
    expect(badge?.textContent).toBe('5');
    expect(container.querySelector('.shell-bell__badge--error')).toBeNull();
    expect(bellLabel()).toContain('5');
    expect(bellLabel().toLowerCase()).toContain('unread');
  });

  it('caps the numeric badge at 99+', () => {
    useUnreadNotificationCount.mockReturnValue({ data: 150, isError: false });
    const { container } = renderBell();

    expect(
      container.querySelector('.shell-bell__badge:not(.shell-bell__badge--error)')?.textContent
    ).toBe('99+');
  });
});

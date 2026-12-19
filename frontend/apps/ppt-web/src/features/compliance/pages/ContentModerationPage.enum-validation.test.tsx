/// <reference types="vitest/globals" />
/**
 * ContentModerationPage server-enum validation regression test.
 *
 * History: the page built its `ModerationCase[]` from the moderation list API
 * by asserting each server-sourced enum into the UI union with an unchecked
 * cast — `c.content_type as ModerationCase['content_type']`,
 * `c.violation_type as …`, `c.status as …`. The moderation API's JSON is typed
 * but never runtime-validated (it comes straight from `response.json()` in
 * `@ppt/api-client`), so an API/schema drift could push an out-of-union value
 * straight into the compliance queue and its audit trail without the UI
 * noticing (code-review finding: unvalidated type cast).
 *
 * The page now validates each value with a runtime guard
 * (`isModeratedContentType` / `isViolationType` / `isModerationStatus`) and
 * falls back safely: an unrecognized `status` becomes `pending` so the case
 * still surfaces for human review (never hidden or shown as resolved), and an
 * unrecognized `violation_type` becomes "not specified". These tests lock the
 * guards' contract and the page-level normalization in.
 */
import { useModerationCases, useModerationStats } from '@ppt/api-client';
import { render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ToastProvider } from '../../../components';
import {
  isModeratedContentType,
  isModerationStatus,
  isViolationType,
} from '../components/ModerationCaseCard';
import { ContentModerationPage } from './ContentModerationPage';

vi.mock('react-router-dom', async (importActual) => {
  const actual = await importActual<typeof import('react-router-dom')>();
  return { ...actual, useNavigate: () => vi.fn() };
});

vi.mock('@ppt/api-client', () => ({
  useModerationCases: vi.fn(() => ({ data: { cases: [] }, isLoading: false, error: null })),
  useModerationStats: vi.fn(() => ({ data: undefined })),
  useModerationTemplates: vi.fn(() => ({ data: undefined })),
  useAssignModerationCase: vi.fn(() => ({ mutate: vi.fn(), isPending: false })),
  useTakeModerationAction: vi.fn(() => ({ mutate: vi.fn(), isPending: false })),
  useDecideModerationAppeal: vi.fn(() => ({ mutate: vi.fn(), isPending: false })),
}));

describe('moderation enum narrowing guards', () => {
  it('accepts every member of each union', () => {
    for (const v of [
      'listing',
      'listing_photo',
      'user_profile',
      'review',
      'comment',
      'message',
      'announcement',
      'document',
      'community_post',
    ]) {
      expect(isModeratedContentType(v)).toBe(true);
    }
    for (const v of ['spam', 'harassment', 'fraud', 'other']) {
      expect(isViolationType(v)).toBe(true);
    }
    for (const v of ['pending', 'under_review', 'appealed', 'appeal_approved']) {
      expect(isModerationStatus(v)).toBe(true);
    }
  });

  it('rejects out-of-union values (the cast risk)', () => {
    for (const v of ['hologram', 'Listing', '', 'LISTING']) {
      expect(isModeratedContentType(v)).toBe(false);
    }
    for (const v of ['Spam', 'frobnicated', '']) {
      expect(isViolationType(v)).toBe(false);
    }
    // A status the UI does not model must not pass the guard — pre-fix it would
    // have been cast straight into the queue.
    for (const v of ['frobnicated', 'Pending', 'quarantined', '']) {
      expect(isModerationStatus(v)).toBe(false);
    }
  });
});

describe('ContentModerationPage normalizes out-of-union API enums', () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  it('renders a case whose server status is outside the union with the safe pending fallback', () => {
    const driftingCase = {
      id: 'drift-1',
      content_type: 'hologram', // not a modeled ContentType
      content_id: 'content-1',
      content_preview: 'suspect content',
      owner_id: 'owner-1',
      owner_name: 'Owner One',
      violation_type: 'frobnicated', // not a modeled ViolationType
      status: 'quarantined', // not a modeled ModerationCaseStatus
      priority: 2,
      assigned_to_name: undefined,
      reported_at: '2026-01-01T00:00:00Z',
      is_appeal: false,
    };
    vi.mocked(useModerationCases).mockReturnValue({
      data: { cases: [driftingCase] },
      isLoading: false,
      error: null,
      // biome-ignore lint/suspicious/noExplicitAny: partial TanStack Query result is enough for this render.
    } as any);
    vi.mocked(useModerationStats).mockReturnValue({
      data: undefined,
      // biome-ignore lint/suspicious/noExplicitAny: partial TanStack Query result is enough for this render.
    } as any);

    render(
      <ToastProvider>
        <ContentModerationPage />
      </ToastProvider>
    );

    // The case is still rendered (never silently dropped) ...
    expect(screen.getByText('#drift-1')).toBeInTheDocument();
    // ... and its status is normalized to the safe `pending` fallback, so the
    // raw out-of-union value never reaches the status badge / audit trail.
    expect(screen.queryByText(/quarantined/i)).not.toBeInTheDocument();
    const badge = document.querySelector('.moderation-status-badge');
    expect(badge).not.toBeNull();
    expect(badge?.className).toContain('pending');
    expect(badge?.className).not.toContain('quarantined');
  });
});

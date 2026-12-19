/**
 * ComplianceDashboardPage i18n regression tests (Epic 41, Story 41.3).
 *
 * Code-review finding (code-review-ppt-web-ui-compliance-prompt-i18n-gap):
 * the compliance dashboard page and its stats widget shipped with hardcoded
 * English copy instead of going through react-i18next. These tests lock in
 * the fix:
 *  - user-facing copy renders via `t()` (English copy under the test bundle),
 *  - no bare `complianceDashboard.*` translation key ever leaks into the DOM
 *    (which would be the signature of a missing/unwired key), and
 *  - interpolated counts resolve (no raw `{{total}}` / `{{selected}}`).
 */

/// <reference types="vitest/globals" />
import type { GovernmentPortalStats, RegulatorySubmission } from '@ppt/api-client';
import { render, screen } from '@testing-library/react';
import i18n from 'i18next';
import sk from '../../../../messages/sk.json';
import { ComplianceDashboardPage } from './ComplianceDashboardPage';

const noop = () => {};
const asyncNoop = async () => {};

const stats: GovernmentPortalStats = {
  totalConnections: 4,
  activeConnections: 3,
  totalSubmissions: 12,
  submissionsThisMonth: 2,
  pendingSubmissions: 5,
  rejectedSubmissions: 1,
  upcomingDueDates: [],
};

const submission: RegulatorySubmission = {
  id: 'sub-1',
  organizationId: 'org-1',
  submissionReference: 'REF-001',
  reportType: 'guest_registration',
  reportPeriodStart: '2026-08-01T00:00:00Z',
  reportPeriodEnd: '2026-08-31T00:00:00Z',
  reportData: {},
  status: 'validated',
  submissionAttempts: 0,
  createdAt: '2026-08-01T00:00:00Z',
  updatedAt: '2026-08-01T00:00:00Z',
};

function renderPage(overrides: Partial<Parameters<typeof ComplianceDashboardPage>[0]> = {}) {
  return render(
    <ComplianceDashboardPage
      stats={stats}
      pendingSubmissions={[submission]}
      onNavigateToSubmission={noop}
      onNavigateToNewSubmission={noop}
      onBatchSubmit={asyncNoop}
      {...overrides}
    />
  );
}

describe('ComplianceDashboardPage i18n', () => {
  it('renders localized copy (not bare translation keys)', () => {
    renderPage();

    expect(screen.getByRole('heading', { name: 'Compliance Dashboard' })).toBeInTheDocument();
    expect(
      screen.getByText('Monitor government portal submissions and compliance status')
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'New Submission' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Overview' })).toBeInTheDocument();

    // Stats widget labels come from the complianceDashboard.stats.* namespace.
    expect(screen.getByText('Total Connections')).toBeInTheDocument();
    expect(screen.getByText('Active Connections')).toBeInTheDocument();
    expect(screen.getByText('Rejected')).toBeInTheDocument();

    // Table headers.
    expect(screen.getByRole('columnheader', { name: 'Reference' })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Status' })).toBeInTheDocument();
  });

  it('interpolates counts into the pending-submissions heading', () => {
    renderPage();

    expect(screen.getByRole('heading', { name: 'Pending Submissions (1)' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Submit Selected (0)' })).toBeInTheDocument();
    // No raw interpolation placeholder should survive.
    expect(screen.queryByText(/\{\{total\}\}|\{\{selected\}\}/)).not.toBeInTheDocument();
  });

  it('shows the localized empty state when there are no pending submissions', () => {
    renderPage({ pendingSubmissions: [] });

    expect(screen.getByRole('heading', { name: 'All caught up!' })).toBeInTheDocument();
    expect(screen.getByText('No pending submissions at this time.')).toBeInTheDocument();
  });

  it('never leaks a bare complianceDashboard.* i18n key into the DOM', () => {
    const { container } = renderPage();
    expect(container.textContent ?? '').not.toMatch(/complianceDashboard\./);
  });

  // Regression guard: with hardcoded English copy (the pre-fix state) switching
  // the active locale would still render English. Rendering the Slovak bundle
  // proves the copy actually flows through react-i18next.
  it('renders translated copy when the locale changes (not hardcoded English)', async () => {
    i18n.addResourceBundle('sk', 'translation', sk, true, true);
    await i18n.changeLanguage('sk');
    try {
      renderPage();
      expect(
        screen.getByRole('heading', { name: sk.complianceDashboard.title })
      ).toBeInTheDocument();
      expect(
        screen.getByRole('button', { name: sk.complianceDashboard.newSubmission })
      ).toBeInTheDocument();
      expect(screen.getByText(sk.complianceDashboard.stats.totalConnections)).toBeInTheDocument();
      // The English copy must NOT be present under the Slovak locale.
      expect(screen.queryByText('Compliance Dashboard')).not.toBeInTheDocument();
    } finally {
      await i18n.changeLanguage('en');
    }
  });
});

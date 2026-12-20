'use client';

/**
 * Agency Inquiries page (UC-49.5).
 *
 * Lists inquiries received for the signed-in user's listings/agency via
 * `useReceivedInquiries` (`GET /api/v1/inquiries`, scoped to the realtor).
 */

import type { Inquiry, InquiryStatus } from '@ppt/reality-api-client';
import { useReceivedInquiries } from '@ppt/reality-api-client';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import { ProtectedRoute } from '@/components/auth';
import { Footer, Header } from '@/components/ui';
import { Link } from '@/i18n/routing';
import { formatDate } from '@/lib/format';

const STATUS_VALUES: ReadonlyArray<InquiryStatus | 'all'> = [
  'all',
  'pending',
  'responded',
  'scheduled',
  'completed',
  'cancelled',
];

function statusBadgeColor(status: InquiryStatus): string {
  switch (status) {
    case 'pending':
      return 'var(--ppt-color-warning)';
    case 'responded':
      return 'var(--ppt-color-primary)';
    case 'scheduled':
      return '#7c3aed';
    case 'completed':
      return 'var(--ppt-color-success-hover)';
    case 'cancelled':
      return 'var(--ppt-fg-muted)';
  }
}

function InquiryRow({ inquiry }: { inquiry: Inquiry }) {
  const t = useTranslations('agencyInquiries');
  const locale = useLocale();
  return (
    <li className="row">
      <div className="row-main">
        <Link href={`/listings/${inquiry.listingId}`} className="title">
          {inquiry.listingTitle || t('viewListing')}
        </Link>
        <p className="meta">
          {inquiry.name} · {inquiry.email}
          {inquiry.phone ? ` · ${inquiry.phone}` : ''}
        </p>
        <p className="message">{inquiry.message}</p>
      </div>
      <div className="row-side">
        <span className="badge" style={{ background: statusBadgeColor(inquiry.status) }}>
          {t(`status.${inquiry.status}`)}
        </span>
        <span className="time">{formatDate(inquiry.createdAt, locale)}</span>
      </div>
      <style jsx>{`
        .row {
          display: flex; gap: 16px; padding: 16px; background: var(--ppt-bg-surface); border-radius: 8px;
          box-shadow: 0 1px 3px rgba(0,0,0,.06); align-items: flex-start;
        }
        .row-main { flex: 1; min-width: 0; }
        .title { display: block; font-weight: 600; color: var(--ppt-fg-primary); text-decoration: none; }
        .title:hover { text-decoration: underline; }
        .meta { font-size: 13px; color: var(--ppt-fg-muted); margin: 4px 0 8px; }
        .message {
          font-size: 14px; color: var(--ppt-fg-secondary); margin: 0;
          display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden;
        }
        .row-side { display: flex; flex-direction: column; align-items: flex-end; gap: 6px; flex-shrink: 0; }
        .badge { color: var(--ppt-fg-on-accent); font-size: 11px; padding: 2px 10px; border-radius: 999px; text-transform: uppercase; letter-spacing: .5px; }
        .time { font-size: 12px; color: var(--ppt-fg-subtle); }
      `}</style>
    </li>
  );
}

function AgencyInquiriesContent() {
  const t = useTranslations('agencyInquiries');
  // Pager copy is shared with the buyer inquiries page.
  const tPager = useTranslations('pages.inquiries');
  const [statusFilter, setStatusFilter] = useState<InquiryStatus | 'all'>('all');
  // The endpoint is paged (20 rows); without a pager every inquiry past the
  // first page was unreachable.
  const [page, setPage] = useState(1);
  const { data, isLoading, error } = useReceivedInquiries(
    statusFilter === 'all' ? undefined : statusFilter,
    page
  );
  const totalPages = data?.totalPages ?? 1;

  const inquiries = data?.data ?? [];

  return (
    <div className="container">
      <header className="head">
        <h1 className="title">{t('title')}</h1>
        <p className="subtitle">{t('subtitle')}</p>
      </header>

      <div className="filters">
        {STATUS_VALUES.map((value) => (
          <button
            type="button"
            key={value}
            className={`chip ${statusFilter === value ? 'chip-active' : ''}`}
            onClick={() => {
              setStatusFilter(value);
              setPage(1);
            }}
          >
            {t(`status.${value}`)}
          </button>
        ))}
      </div>

      {isLoading && <p className="state">{t('loading')}</p>}
      {error && <p className="state error">{t('loadError')}</p>}
      {!isLoading && !error && inquiries.length === 0 && <p className="state">{t('empty')}</p>}

      <ul className="list">
        {inquiries.map((inquiry) => (
          <InquiryRow key={inquiry.id} inquiry={inquiry} />
        ))}
      </ul>

      {totalPages > 1 && (
        <div className="pager">
          <button
            type="button"
            className="chip"
            disabled={page <= 1}
            onClick={() => setPage((p) => p - 1)}
          >
            {tPager('previous')}
          </button>
          <span className="pager-info">{tPager('pageInfo', { page, total: totalPages })}</span>
          <button
            type="button"
            className="chip"
            disabled={page >= totalPages}
            onClick={() => setPage((p) => p + 1)}
          >
            {tPager('next')}
          </button>
        </div>
      )}

      <style jsx>{`
        .container { max-width: 960px; margin: 0 auto; padding: 32px 16px; }
        .head { margin-bottom: 16px; }
        .title { font-size: 2rem; font-weight: 700; color: var(--ppt-fg-primary); margin: 0 0 4px; }
        .subtitle { color: var(--ppt-fg-muted); margin: 0; }
        .filters { display: flex; gap: 8px; margin: 16px 0 24px; flex-wrap: wrap; }
        .chip {
          padding: 6px 14px; border-radius: 999px; border: 1px solid var(--ppt-border-strong);
          background: var(--ppt-bg-surface); color: var(--ppt-fg-secondary); font-size: 14px; cursor: pointer;
        }
        .chip:hover { border-color: var(--ppt-fg-subtle); }
        .chip-active { background: var(--ppt-color-primary); color: var(--ppt-fg-on-accent); border-color: var(--ppt-color-primary); }
        .state { padding: 32px; text-align: center; color: var(--ppt-fg-muted); }
        .error { color: var(--ppt-color-danger-hover); }
        .list { display: flex; flex-direction: column; gap: 12px; padding: 0; margin: 0; list-style: none; }
        .pager { display: flex; align-items: center; justify-content: center; gap: 16px; margin-top: 24px; }
        .pager-info { font-size: 14px; color: var(--ppt-fg-secondary); }
        .chip:disabled { opacity: .5; cursor: not-allowed; }
      `}</style>
    </div>
  );
}

export default function AgencyInquiriesPage() {
  return (
    <div className="page">
      <Header />
      <main>
        <ProtectedRoute>
          <AgencyInquiriesContent />
        </ProtectedRoute>
      </main>
      <Footer />
      <style jsx>{`
        .page { min-height: 100vh; display: flex; flex-direction: column; background: var(--ppt-bg-app); }
        main { flex: 1; }
      `}</style>
    </div>
  );
}

'use client';

/**
 * Realtor analytics page (UC-51.10).
 *
 * Displays headline performance metrics for the signed-in realtor.
 */

import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import { ProtectedRoute } from '@/components/auth';
import { Footer, Header } from '@/components/ui';
import { formatNumber } from '@/lib/format';
import { getMyRealtorAnalytics, type RealtorAnalytics, RealtorApiError } from '@/lib/realtor-api';
import { useRealtorErrorMessage } from '@/lib/realtor-error';

const EMPTY_ANALYTICS: RealtorAnalytics = {
  totalListings: 0,
  activeListings: 0,
  totalViews: 0,
  totalInquiries: 0,
  conversionRate: 0,
};

function StatCard({ label, value }: { label: string; value: string }) {
  return (
    <div className="stat">
      <span className="stat-label">{label}</span>
      <span className="stat-value">{value}</span>
      <style jsx>{`
        .stat {
          background: var(--ppt-bg-surface); padding: 20px; border-radius: 12px;
          box-shadow: 0 1px 3px rgba(0,0,0,.1); display: flex; flex-direction: column; gap: 8px;
        }
        .stat-label { font-size: 12px; text-transform: uppercase; letter-spacing: .5px; color: var(--ppt-fg-muted); font-weight: 600; }
        .stat-value { font-size: 1.875rem; font-weight: 700; color: var(--ppt-fg-primary); }
      `}</style>
    </div>
  );
}

function AnalyticsContent() {
  const t = useTranslations('pages.realtorAnalytics');
  const locale = useLocale();
  const describeError = useRealtorErrorMessage();
  const [analytics, setAnalytics] = useState<RealtorAnalytics | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  // Store the raw thrown value and translate at render time so the message
  // tracks the active locale — rendering `RealtorApiError.message` directly
  // leaked developer-facing English error copy to this 6-language portal.
  const [loadError, setLoadError] = useState<unknown>();

  useEffect(() => {
    let cancelled = false;
    setIsLoading(true);
    setLoadError(undefined);
    getMyRealtorAnalytics()
      .then((value) => {
        if (!cancelled) setAnalytics(value);
      })
      .catch((err) => {
        if (cancelled) return;
        // A signed-in user without a realtor profile (e.g. a private seller
        // who only used the /sell wizard) has no counters yet: that is an
        // empty state, not a "Request failed (404)" load error.
        if (err instanceof RealtorApiError && err.status === 404) {
          setAnalytics(EMPTY_ANALYTICS);
          return;
        }
        setLoadError(err);
      })
      .finally(() => {
        if (!cancelled) setIsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <div className="container">
      <header className="head">
        <div>
          <h1 className="title">{t('title')}</h1>
          <p className="subtitle">{t('subtitle')}</p>
        </div>
      </header>

      {isLoading && <p className="state">{t('loading')}</p>}
      {loadError != null && (
        <p className="state error">{describeError(loadError, 'errorLoadAnalytics')}</p>
      )}

      {analytics && (
        <div className="grid">
          <StatCard
            label={t('totalListings')}
            value={formatNumber(analytics.totalListings, locale)}
          />
          <StatCard
            label={t('activeListings')}
            value={formatNumber(analytics.activeListings, locale)}
          />
          <StatCard label={t('totalViews')} value={formatNumber(analytics.totalViews, locale)} />
          <StatCard label={t('inquiries')} value={formatNumber(analytics.totalInquiries, locale)} />
          <StatCard
            label={t('conversionRate')}
            value={formatNumber(analytics.conversionRate, locale, {
              style: 'percent',
              minimumFractionDigits: 1,
              maximumFractionDigits: 1,
            })}
          />
        </div>
      )}

      <style jsx>{`
        .container { max-width: 960px; margin: 0 auto; padding: 32px 16px; }
        .head { display: flex; justify-content: space-between; align-items: flex-end; gap: 16px; margin-bottom: 24px; flex-wrap: wrap; }
        .title { font-size: 2rem; font-weight: 700; color: var(--ppt-fg-primary); margin: 0 0 4px; }
        .subtitle { color: var(--ppt-fg-muted); margin: 0; }
        .state { padding: 32px; text-align: center; color: var(--ppt-fg-muted); }
        .error { color: var(--ppt-color-danger-hover); }
        .grid {
          display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
          gap: 16px;
        }
      `}</style>
    </div>
  );
}

export default function RealtorAnalyticsPage() {
  return (
    <div className="page">
      <Header />
      <main>
        <ProtectedRoute>
          <AnalyticsContent />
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

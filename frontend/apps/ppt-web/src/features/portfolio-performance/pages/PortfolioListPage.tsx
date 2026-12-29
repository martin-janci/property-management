// Epic 144: Portfolio Performance Analytics - Portfolio List Page
import { type PerformancePortfolio, usePortfolios } from '@ppt/api-client';
import type React from 'react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { getErrorMessage } from '../../../lib/api';
import { PortfolioCard } from '../components';

interface PortfolioListPageProps {
  onSelectPortfolio: (portfolioId: string) => void;
  onCreatePortfolio: () => void;
}

// --- Decimal helpers ------------------------------------------------------
// The api-server serializes `rust_decimal::Decimal` as a JSON string, so the
// monetary / ratio totals arrive as strings. Convert at the edge.
const num = (v: string | null | undefined): number => (v == null ? 0 : Number(v));
const optNum = (v: string | null | undefined): number | undefined =>
  v == null ? undefined : Number(v);

// Response (snake_case + Decimal strings) → PortfolioCard props.
function mapPortfolio(p: PerformancePortfolio) {
  return {
    id: p.id,
    name: p.name,
    description: p.description ?? undefined,
    totalValue: num(p.total_current_value),
    totalEquity: num(p.total_equity),
    totalDebt: num(p.total_debt),
    propertyCount: p.property_count ?? 0,
    targetReturnPct: optNum(p.target_return_pct),
    currency: p.currency,
    isActive: p.is_active,
  };
}

export const PortfolioListPage: React.FC<PortfolioListPageProps> = ({
  onSelectPortfolio,
  onCreatePortfolio,
}) => {
  const { t } = useTranslation();
  const [showInactive, setShowInactive] = useState(false);
  // Always fetch the full set; the "show inactive" toggle filters client-side
  // so switching it never triggers a refetch.
  const portfoliosQuery = usePortfolios();

  const portfolios = (portfoliosQuery.data ?? []).map(mapPortfolio);

  const filteredPortfolios = showInactive ? portfolios : portfolios.filter((p) => p.isActive);

  const totalStats = portfolios
    .filter((p) => p.isActive)
    .reduce(
      (acc, p) => ({
        totalValue: acc.totalValue + p.totalValue,
        totalEquity: acc.totalEquity + p.totalEquity,
        propertyCount: acc.propertyCount + p.propertyCount,
      }),
      { totalValue: 0, totalEquity: 0, propertyCount: 0 }
    );

  const formatCurrency = (value: number) => {
    return new Intl.NumberFormat('en-US', {
      style: 'currency',
      currency: 'EUR',
      minimumFractionDigits: 0,
      maximumFractionDigits: 0,
    }).format(value);
  };

  return (
    <div className="space-y-6">
      {/* Header */}
      <div className="flex justify-between items-center">
        <div>
          <h1 className="text-2xl font-bold text-gray-900">{t('portfolio.list.title')}</h1>
          <p className="text-sm text-gray-500">{t('portfolio.list.subtitle')}</p>
        </div>
        <button
          type="button"
          onClick={onCreatePortfolio}
          className="px-4 py-2 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700"
        >
          {t('portfolio.list.createPortfolio')}
        </button>
      </div>

      {portfoliosQuery.isLoading ? (
        <div className="flex items-center justify-center py-24 text-sm text-gray-500">
          {t('portfolio.list.loading')}
        </div>
      ) : portfoliosQuery.isError ? (
        <div className="rounded-lg border border-red-200 bg-red-50 p-6">
          <h2 className="text-sm font-semibold text-red-800">{t('portfolio.list.loadError')}</h2>
          <p className="mt-1 text-sm text-red-700">{getErrorMessage(portfoliosQuery.error)}</p>
          <button
            type="button"
            onClick={() => portfoliosQuery.refetch()}
            className="mt-4 px-4 py-2 text-sm font-medium text-white bg-red-600 rounded-md hover:bg-red-700"
          >
            {t('portfolio.list.retry')}
          </button>
        </div>
      ) : (
        <>
          {/* Summary Stats */}
          <div className="bg-white rounded-lg shadow-md p-6">
            <h2 className="text-sm font-medium text-gray-500 mb-4">
              {t('portfolio.list.totalHoldings')}
            </h2>
            <div className="grid grid-cols-4 gap-6">
              <div>
                <p className="text-2xl font-bold text-gray-900">
                  {filteredPortfolios.filter((p) => p.isActive).length}
                </p>
                <p className="text-sm text-gray-500">{t('portfolio.list.activePortfolios')}</p>
              </div>
              <div>
                <p className="text-2xl font-bold text-gray-900">
                  {formatCurrency(totalStats.totalValue)}
                </p>
                <p className="text-sm text-gray-500">{t('portfolio.list.totalValue')}</p>
              </div>
              <div>
                <p className="text-2xl font-bold text-green-600">
                  {formatCurrency(totalStats.totalEquity)}
                </p>
                <p className="text-sm text-gray-500">{t('portfolio.list.totalEquity')}</p>
              </div>
              <div>
                <p className="text-2xl font-bold text-gray-900">{totalStats.propertyCount}</p>
                <p className="text-sm text-gray-500">{t('portfolio.list.totalProperties')}</p>
              </div>
            </div>
          </div>

          {/* Filter */}
          <div className="flex items-center">
            <label className="flex items-center cursor-pointer">
              <input
                type="checkbox"
                checked={showInactive}
                onChange={(e) => setShowInactive(e.target.checked)}
                className="h-4 w-4 text-blue-600 focus:ring-blue-500 border-gray-300 rounded"
              />
              <span className="ml-2 text-sm text-gray-600">{t('portfolio.list.showInactive')}</span>
            </label>
          </div>

          {/* Portfolio Grid */}
          <div className="grid grid-cols-3 gap-6">
            {filteredPortfolios.map((portfolio) => (
              <PortfolioCard
                key={portfolio.id}
                {...portfolio}
                onClick={() => onSelectPortfolio(portfolio.id)}
              />
            ))}
          </div>

          {filteredPortfolios.length === 0 && (
            <div className="text-center py-12 bg-gray-50 rounded-lg">
              <svg
                className="mx-auto h-12 w-12 text-gray-400"
                fill="none"
                viewBox="0 0 24 24"
                stroke="currentColor"
              >
                <path
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  strokeWidth={2}
                  d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4"
                />
              </svg>
              <h3 className="mt-2 text-sm font-medium text-gray-900">
                {t('portfolio.list.emptyTitle')}
              </h3>
              <p className="mt-1 text-sm text-gray-500">{t('portfolio.list.emptyDetail')}</p>
              <div className="mt-6">
                <button
                  type="button"
                  onClick={onCreatePortfolio}
                  className="px-4 py-2 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700"
                >
                  {t('portfolio.list.createPortfolio')}
                </button>
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
};

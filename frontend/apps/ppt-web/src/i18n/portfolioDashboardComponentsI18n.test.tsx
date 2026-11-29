/// <reference types="vitest/globals" />
/**
 * Portfolio Dashboard child components (Epic 144 — Portfolio Performance
 * Analytics) must be fully localized. The three components rendered inside
 * `PortfolioDashboardPage` — `CashFlowChart`, `PropertyCard` and
 * `FinancialMetricsTable` — previously emitted hardcoded English chrome
 * ("Cash Flow Trend", "Total Income", "Current Value", "Cap Rate",
 * "Needs Attention", "No metrics available", …). They now route every
 * user-facing string through `t('portfolio.cashFlow.*' | 'portfolio.propertyCard.*'
 * | 'portfolio.metricsTable.*')`.
 *
 * Two guarantees:
 *   1. RENDER — the components resolve their keys to real copy (the global test
 *      i18n is seeded with the English bundle in `src/test/setup.ts`), so a
 *      missing key would surface as a bare `portfolio.*` token and fail here.
 *   2. PARITY — every key the components read is a non-empty string in all six
 *      shipped locales, so a dropped translation fails CI instead of silently
 *      falling back to the key or to English.
 */
import { render, screen } from '@testing-library/react';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';
import {
  CashFlowChart,
  FinancialMetricsTable,
  PropertyCard,
} from '../features/portfolio-performance/components';

type Json = Record<string, unknown>;
const BUNDLES: Record<string, Json> = { en, sk, cs, de, pl, hu };

function getPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, part) => {
    if (acc === null || typeof acc !== 'object') return undefined;
    return (acc as Json)[part];
  }, obj);
}

// Every key read by the three dashboard child components.
const CASH_FLOW_KEYS = [
  'title',
  'empty',
  'totalIncome',
  'totalExpenses',
  'totalNoi',
  'totalNetCashFlow',
  'tooltipIncome',
  'tooltipExpenses',
  'tooltipNet',
  'legendIncome',
  'legendExpenses',
  'legendNet',
].map((k) => `portfolio.cashFlow.${k}`);

const PROPERTY_CARD_KEYS = [
  'statusExcellent',
  'statusGood',
  'statusFair',
  'statusNeedsAttention',
  'statusNoData',
  'currentValue',
  'equity',
  'noi',
  'capRate',
  'cashOnCash',
  'dscr',
  'ltv',
  'monthlyCashFlow',
].map((k) => `portfolio.propertyCard.${k}`);

const METRICS_TABLE_KEYS = [
  'defaultTitle',
  'empty',
  'colProperty',
  'colNoi',
  'colCapRate',
  'colCashOnCash',
  'colIrr',
  'colDscr',
  'colEquityMultiple',
  'colPeriod',
  'portfolioRow',
  'legendGood',
  'legendFair',
  'legendNeedsAttention',
  'legendGoodRange',
  'legendFairRange',
  'legendNeedsAttentionRange',
].map((k) => `portfolio.metricsTable.${k}`);

const KEYS = [...CASH_FLOW_KEYS, ...PROPERTY_CARD_KEYS, ...METRICS_TABLE_KEYS];

// Keys that carry interpolation placeholders the components rely on.
const INTERPOLATED: Record<string, string[]> = {
  'portfolio.cashFlow.tooltipIncome': ['{{value}}'],
  'portfolio.cashFlow.tooltipExpenses': ['{{value}}'],
  'portfolio.cashFlow.tooltipNet': ['{{value}}'],
};

describe('portfolio dashboard child components — render', () => {
  it('CashFlowChart renders localized labels (not bare keys)', () => {
    render(
      <CashFlowChart
        currency="EUR"
        data={[
          {
            period: '2026-01',
            periodDate: '2026-01-01',
            grossIncome: 1000,
            operatingExpenses: 400,
            noi: 600,
            netCashFlow: 500,
          },
        ]}
      />
    );
    expect(screen.getByText(en.portfolio.cashFlow.title)).toBeInTheDocument();
    expect(screen.getByText(en.portfolio.cashFlow.totalIncome)).toBeInTheDocument();
    // legendIncome ("Income") is an exact-match distinct from "Total Income".
    expect(screen.getByText(en.portfolio.cashFlow.legendIncome)).toBeInTheDocument();
    expect(screen.queryByText(/^portfolio\.cashFlow\./)).toBeNull();
  });

  it('CashFlowChart renders the localized empty state', () => {
    render(<CashFlowChart currency="EUR" data={[]} />);
    expect(screen.getByText(en.portfolio.cashFlow.empty)).toBeInTheDocument();
  });

  it('PropertyCard renders localized status + field labels', () => {
    render(
      <PropertyCard
        id="p-1"
        propertyName="Main St 1"
        currentValue={500000}
        equity={200000}
        noi={30000}
        capRate={6.5}
        ltv={60}
        monthlyCashFlow={2500}
        performanceStatus="needs_attention"
        currency="EUR"
      />
    );
    expect(screen.getByText(en.portfolio.propertyCard.statusNeedsAttention)).toBeInTheDocument();
    expect(screen.getByText(en.portfolio.propertyCard.currentValue)).toBeInTheDocument();
    expect(screen.getByText(en.portfolio.propertyCard.monthlyCashFlow)).toBeInTheDocument();
    expect(screen.queryByText(/^portfolio\.propertyCard\./)).toBeNull();
  });

  it('FinancialMetricsTable renders localized headers + legend', () => {
    render(
      <FinancialMetricsTable
        metrics={[
          {
            propertyId: 'p-1',
            propertyName: 'Main St 1',
            noi: 30000,
            capRate: 7,
            dscr: 1.3,
            period: '2026-YTD',
            currency: 'EUR',
          },
        ]}
      />
    );
    expect(screen.getByText(en.portfolio.metricsTable.defaultTitle)).toBeInTheDocument();
    expect(screen.getByText(en.portfolio.metricsTable.colCapRate)).toBeInTheDocument();
    expect(screen.getByText(en.portfolio.metricsTable.legendNeedsAttention)).toBeInTheDocument();
    expect(screen.queryByText(/^portfolio\.metricsTable\./)).toBeNull();
  });

  it('FinancialMetricsTable renders the localized empty state', () => {
    render(<FinancialMetricsTable metrics={[]} />);
    expect(screen.getByText(en.portfolio.metricsTable.empty)).toBeInTheDocument();
  });
});

describe('portfolio dashboard child components — locale parity', () => {
  for (const [lang, bundle] of Object.entries(BUNDLES)) {
    it(`${lang} has every key`, () => {
      const missing = KEYS.filter((key) => {
        const v = getPath(bundle, key);
        return typeof v !== 'string' || v.trim() === '';
      });
      expect(missing).toEqual([]);
    });

    it(`${lang} preserves interpolation placeholders`, () => {
      const broken = Object.entries(INTERPOLATED).flatMap(([key, tokens]) => {
        const v = getPath(bundle, key);
        if (typeof v !== 'string') return [key];
        return tokens.filter((tok) => !v.includes(tok)).map((tok) => `${key} missing ${tok}`);
      });
      expect(broken).toEqual([]);
    });
  }

  it('uses the agreed Slovak terminology', () => {
    expect(getPath(sk, 'portfolio.cashFlow.title')).toBe('Vývoj cash flow');
    expect(getPath(sk, 'portfolio.propertyCard.statusNeedsAttention')).toBe('Vyžaduje pozornosť');
    expect(getPath(sk, 'portfolio.metricsTable.defaultTitle')).toBe('Finančné metriky');
  });
});

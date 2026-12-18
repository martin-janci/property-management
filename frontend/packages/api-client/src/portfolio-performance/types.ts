/**
 * Portfolio Performance Analytics API types (Epic 144).
 *
 * These mirror the `db::models::portfolio_performance` structs served by the
 * api-server under `/api/v1/portfolio-performance`. The backend serializes
 * `rust_decimal::Decimal` with the `serde-str` feature, so every monetary /
 * ratio value arrives on the wire as a JSON **string** (e.g. `"2500000.00"`).
 * Those fields are typed as `string` here and converted at the edge by callers.
 * Integer counts (`i32`) and percentiles arrive as real JSON numbers.
 */

/**
 * GET /portfolios and GET /portfolios/{id}
 *
 * Mirrors the `PerformancePortfolio` struct served by the api-server
 * (`/api/v1/portfolio-performance/portfolios`). Decimal fields (monetary totals
 * and `target_return_pct`) arrive as JSON strings; integer counts arrive as
 * real JSON numbers. Callers convert the string fields at the edge.
 */
export interface PerformancePortfolio {
  id: string;
  organization_id: string;
  name: string;
  description: string | null;
  target_return_pct: string | null;
  target_exit_year: number | null;
  investment_strategy: string | null;
  total_invested: string | null;
  total_current_value: string | null;
  total_equity: string | null;
  total_debt: string | null;
  property_count: number | null;
  currency: string;
  is_active: boolean;
  created_at: string;
  updated_at: string;
  created_by: string | null;
}

export interface ListPortfoliosParams {
  /** When true, the api-server returns only active portfolios. */
  active_only?: boolean;
}

/** GET /portfolios/{id}/dashboard/summary */
export interface DashboardSummary {
  total_portfolio_value: string;
  total_equity: string;
  total_debt: string;
  debt_to_equity_ratio: string | null;
  ltv_ratio: string | null;
  ytd_noi: string;
  ytd_cash_flow: string;
  ytd_return_pct: string | null;
  property_count: number;
  total_units: number | null;
  occupied_units: number | null;
  occupancy_rate: string | null;
  currency: string;
  as_of_date: string;
}

/** GET /portfolios/{id}/dashboard/property-cards */
export interface PropertyPerformanceCard {
  property_id: string;
  property_name: string;
  building_address: string | null;
  current_value: string;
  equity: string;
  ltv: string | null;
  noi: string;
  cap_rate: string | null;
  cash_on_cash: string | null;
  dscr: string | null;
  occupancy_rate: string | null;
  monthly_cash_flow: string | null;
  vs_benchmark_pct: string | null;
  performance_status: string;
  currency: string;
}

/** GET /portfolios/{id}/dashboard/cash-flow-trend */
export interface CashFlowTrendPoint {
  period: string;
  period_date: string;
  gross_income: string;
  operating_expenses: string;
  noi: string;
  debt_service: string | null;
  net_cash_flow: string;
}

/** GET /portfolios/{id}/alerts */
export interface PerformanceAlert {
  id: string;
  portfolio_id: string;
  property_id: string | null;
  alert_type: string;
  severity: string;
  title: string;
  message: string;
  metric_name: string | null;
  current_value: string | null;
  threshold_value: string | null;
  is_read: boolean;
  is_resolved: boolean;
  created_at: string;
}

export interface ListPortfolioAlertsParams {
  unread_only?: boolean;
  limit?: number;
}

/** One property row inside {@link PortfolioMetricsSummary}. */
export interface MetricsSummary {
  property_id: string | null;
  property_name: string | null;
  noi: string;
  cap_rate: string | null;
  cash_on_cash: string | null;
  irr: string | null;
  dscr: string | null;
  equity_multiple: string | null;
  period: string;
  currency: string;
}

/** GET /portfolios/{id}/metrics/summary?period_start=&period_end= */
export interface PortfolioMetricsSummary {
  portfolio_id: string;
  portfolio_name: string;
  period_start: string;
  period_end: string;
  total_noi: string;
  weighted_avg_cap_rate: string | null;
  portfolio_cash_on_cash: string | null;
  portfolio_irr: string | null;
  portfolio_dscr: string | null;
  portfolio_equity_multiple: string | null;
  total_value: string;
  total_equity: string;
  total_debt: string;
  leverage_ratio: string | null;
  property_count: number;
  currency: string;
  property_metrics: MetricsSummary[];
}

export interface MetricsSummaryParams {
  period_start: string;
  period_end: string;
}

/** `metric_period` enum (serialized snake_case by the api-server). */
export type MetricPeriod = 'monthly' | 'quarterly' | 'annual' | 'ytd' | 'since_inception';

/** POST /portfolios/{id}/metrics/calculate body (`CalculateMetricsRequest`). */
export interface CalculateMetricsRequest {
  /** Omit (or `null`) to calculate portfolio-level metrics. */
  property_id?: string | null;
  period_type: MetricPeriod;
  period_start: string;
  period_end: string;
  // Optional override values (decimals serialized as strings).
  property_value?: string | null;
  total_investment?: string | null;
  discount_rate?: string | null;
}

/**
 * POST /portfolios/{id}/metrics/calculate response (`PortfolioFinancialMetrics`).
 *
 * Decimal fields arrive as strings (see module header). Only the subset the
 * dashboard needs is typed strictly; the rest are left optional.
 */
export interface PortfolioFinancialMetrics {
  id: string;
  portfolio_id: string;
  property_id: string | null;
  period_type: MetricPeriod;
  period_start: string;
  period_end: string;
  net_operating_income: string;
  cap_rate: string | null;
  cash_on_cash_return: string | null;
  irr: string | null;
  dscr: string | null;
  equity_multiple: string | null;
  currency: string;
  calculated_at: string;
  created_at: string;
}

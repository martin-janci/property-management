-- Epic 140: Portfolio Analytics — KPI / metric catalog
--
-- `portfolio_trends.metric_name` (00091 / reconciled in 00252) is a free-form
-- VARCHAR(100): any string could be recorded, so dashboards, alert rules and
-- trend queries had no canonical list of which metrics exist, what unit each
-- carries, which are monetary, or the period they are normally reported on.
-- This migration defines that catalog and ties trends to it.
--
-- Two changes:
--   1. `portfolio_metric_catalog` — a system-scoped (global, cross-tenant)
--      reference table enumerating the canonical KPI metric_name values with
--      their unit, category, monetary flag and default period. It is seeded
--      here and is read-only to tenants, so it carries no `organization_id`
--      and no RLS policy (same shape as other static lookup/reference data).
--      A soft (`NOT VALID`) FK from `portfolio_trends.metric_name` documents
--      and enforces the catalog for new writes without failing the migration
--      on any pre-existing free-form rows.
--   2. `portfolio_trends.currency` becomes NOT NULL DEFAULT 'EUR' (it was a
--      nullable VARCHAR(3) added by 00252), matching the NOT NULL currency on
--      property_performance_metrics / portfolio_aggregated_metrics.

-- ---------------------------------------------------------------------------
-- Unit vocabulary for catalog entries
-- ---------------------------------------------------------------------------

CREATE TYPE portfolio_metric_unit AS ENUM (
    'percent',            -- 0-100 rate (occupancy, collection, turnover)
    'ratio',              -- dimensionless ratio (DSCR, cap-rate as ratio)
    'currency',           -- absolute monetary amount (revenue, NOI, expenses)
    'currency_per_unit',  -- monetary amount per rentable unit
    'currency_per_sqm',   -- monetary amount per square metre
    'count',              -- integer count (requests, complaints)
    'days',               -- duration in days
    'months',             -- duration in months
    'hours',              -- duration in hours
    'kwh',                -- energy
    'score'               -- bounded qualitative score (satisfaction)
);

-- ---------------------------------------------------------------------------
-- Metric catalog (system-scoped reference data — no org_id / no RLS)
-- ---------------------------------------------------------------------------

CREATE TABLE portfolio_metric_catalog (
    -- The canonical metric key stored in portfolio_trends.metric_name and
    -- referenced by alert rules. snake_case, stable, used as the natural PK.
    metric_name          VARCHAR(100) PRIMARY KEY,

    display_name         VARCHAR(200) NOT NULL,
    description          TEXT,

    -- Which benchmark_category this KPI belongs to. NULL for metrics that do
    -- not map onto a benchmark_category the application models (e.g. energy).
    category             benchmark_category,

    unit                 portfolio_metric_unit NOT NULL,

    -- True when the metric value is a monetary amount, i.e. the row's
    -- `currency` is meaningful. Derived from `unit` but stored explicitly so
    -- callers can branch without knowing the full unit vocabulary.
    is_monetary          BOOLEAN NOT NULL DEFAULT false,

    -- The aggregation period this metric is normally reported on.
    default_period_type  aggregation_period NOT NULL DEFAULT 'monthly',

    -- Direction hint: true when a higher value is better, false when lower is
    -- better, NULL when neither (purely informational metrics).
    is_higher_better     BOOLEAN,

    -- Allows retiring a metric from pickers without deleting history.
    is_active            BOOLEAN NOT NULL DEFAULT true,

    created_at           TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at           TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Keep is_monetary consistent with the unit vocabulary.
ALTER TABLE portfolio_metric_catalog
    ADD CONSTRAINT portfolio_metric_catalog_monetary_unit_chk
    CHECK (
        is_monetary = (unit IN ('currency', 'currency_per_unit', 'currency_per_sqm'))
    );

CREATE INDEX portfolio_metric_catalog_category_idx
    ON portfolio_metric_catalog(category);
CREATE INDEX portfolio_metric_catalog_active_idx
    ON portfolio_metric_catalog(is_active);

-- ---------------------------------------------------------------------------
-- Seed the canonical KPI catalog
-- ---------------------------------------------------------------------------
-- category values are restricted to the benchmark_category variants the
-- application models (occupancy, revenue, expense, noi, cap_rate, maintenance,
-- tenant_satisfaction); metrics outside that set use category = NULL.
INSERT INTO portfolio_metric_catalog
    (metric_name, display_name, description, category, unit, is_monetary, default_period_type, is_higher_better)
VALUES
    -- Occupancy / tenancy
    ('occupancy_rate',          'Occupancy Rate',             'Share of rentable units that are occupied.',                 'occupancy',          'percent',           false, 'monthly',   true),
    ('tenant_turnover_rate',    'Tenant Turnover Rate',       'Share of tenancies that ended in the period.',               'occupancy',          'percent',           false, 'quarterly', false),
    ('average_lease_term_months','Average Lease Term',        'Mean remaining/agreed lease term across tenancies.',         'occupancy',          'months',            false, 'quarterly', true),

    -- Revenue
    ('gross_rental_income',     'Gross Rental Income',        'Total contractual rental income for the period.',            'revenue',            'currency',          true,  'monthly',   true),
    ('other_income',            'Other Income',               'Non-rent income (parking, fees, services).',                 'revenue',            'currency',          true,  'monthly',   true),
    ('total_revenue',           'Total Revenue',              'Gross rental income plus other income.',                     'revenue',            'currency',          true,  'monthly',   true),
    ('collection_rate',         'Rent Collection Rate',       'Share of billed rent actually collected.',                   'revenue',            'percent',           false, 'monthly',   true),
    ('revenue_per_unit',        'Revenue per Unit',           'Total revenue divided by rentable units.',                   'revenue',            'currency_per_unit', true,  'monthly',   true),

    -- Expense
    ('operating_expenses',      'Operating Expenses',         'Total operating expenditure for the period.',                'expense',            'currency',          true,  'monthly',   false),
    ('expense_per_unit',        'Expense per Unit',           'Operating expenses divided by rentable units.',              'expense',            'currency_per_unit', true,  'monthly',   false),
    ('expense_ratio',           'Expense Ratio',              'Operating expenses as a share of revenue.',                  'expense',            'percent',           false, 'monthly',   false),

    -- NOI / returns
    ('net_operating_income',    'Net Operating Income',       'Revenue minus operating expenses (NOI).',                    'noi',                'currency',          true,  'monthly',   true),
    ('noi_margin',              'NOI Margin',                 'Net operating income as a share of revenue.',                'noi',                'percent',           false, 'monthly',   true),
    ('cap_rate',                'Capitalisation Rate',        'NOI divided by asset value, expressed as a percentage.',     'cap_rate',           'percent',           false, 'annual',    true),
    ('dscr',                    'Debt Service Coverage Ratio','NOI divided by scheduled debt service.',                     NULL,                 'ratio',             false, 'quarterly', true),
    ('estimated_value',         'Estimated Value',            'Estimated market value of the asset / portfolio.',           NULL,                 'currency',          true,  'annual',    true),

    -- Maintenance / operations
    ('maintenance_cost',        'Maintenance Cost',           'Spend on maintenance and repairs in the period.',            'maintenance',        'currency',          true,  'monthly',   false),
    ('maintenance_requests',    'Maintenance Requests',       'Number of maintenance requests raised.',                     'maintenance',        'count',             false, 'monthly',   false),
    ('avg_resolution_time_hours','Avg Resolution Time',       'Mean time to resolve a maintenance request.',                'maintenance',        'hours',             false, 'monthly',   false),

    -- Tenant satisfaction
    ('tenant_satisfaction_score','Tenant Satisfaction',       'Mean tenant satisfaction score.',                            'tenant_satisfaction','score',             false, 'quarterly', true),
    ('complaints_count',        'Complaints',                 'Number of tenant complaints raised.',                        'tenant_satisfaction','count',             false, 'monthly',   false),

    -- Energy (no modelled benchmark_category)
    ('energy_consumption_kwh',  'Energy Consumption',         'Total energy consumption for the period.',                   NULL,                 'kwh',               false, 'monthly',   false)
ON CONFLICT (metric_name) DO NOTHING;

-- ---------------------------------------------------------------------------
-- portfolio_trends: currency NOT NULL DEFAULT, and soft FK to the catalog
-- ---------------------------------------------------------------------------

-- Backfill legacy NULL currencies before tightening the column.
UPDATE portfolio_trends SET currency = 'EUR' WHERE currency IS NULL;

ALTER TABLE portfolio_trends
    ALTER COLUMN currency SET DEFAULT 'EUR',
    ALTER COLUMN currency SET NOT NULL;

-- Tie metric_name to the catalog. NOT VALID so the constraint enforces new
-- inserts/updates (the catalog is now the source of truth) without failing the
-- migration on any pre-existing free-form rows in populated environments.
ALTER TABLE portfolio_trends
    ADD CONSTRAINT portfolio_trends_metric_name_fkey
    FOREIGN KEY (metric_name)
    REFERENCES portfolio_metric_catalog(metric_name)
    ON UPDATE CASCADE
    ON DELETE RESTRICT
    NOT VALID;

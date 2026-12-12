-- Reconcile portfolio_trends and property_comparisons with the
-- PortfolioAnalyticsRepository SQL (follow-up to 00236/00237/00238/00242).
--
-- `PortfolioAnalyticsRepository::{record_trend,get_trends}` and
-- `{create,get,list}_comparison` (and the `PortfolioTrend` /
-- `PortfolioPropertyComparison` models) read and write columns that 00091
-- never created, so every /portfolio-analytics/trends and
-- /portfolio-analytics/comparisons endpoint failed at runtime with
-- `column "..." does not exist`.
--
-- Additive reconciliation: ADD the columns the repository expects, backfill
-- them from the legacy columns where a row already exists, and relax NOT NULL
-- on legacy columns the repository never writes. No column or table is
-- dropped. The existing tenant-isolation RLS policies (00140) key on
-- organization_id and remain valid.

-- ---------------------------------------------------------------------------
-- portfolio_trends
-- ---------------------------------------------------------------------------

ALTER TABLE portfolio_trends
    ADD COLUMN IF NOT EXISTS building_id    UUID REFERENCES buildings(id) ON DELETE CASCADE,
    ADD COLUMN IF NOT EXISTS recorded_at    DATE,
    ADD COLUMN IF NOT EXISTS value          DECIMAL(15, 4),
    ADD COLUMN IF NOT EXISTS previous_value DECIMAL(15, 4),
    ADD COLUMN IF NOT EXISTS change_pct     DECIMAL(10, 4),
    ADD COLUMN IF NOT EXISTS period_type    aggregation_period NOT NULL DEFAULT 'monthly',
    ADD COLUMN IF NOT EXISTS currency       VARCHAR(3),
    ADD COLUMN IF NOT EXISTS notes          TEXT;

-- Backfill legacy rows so the non-Option model fields decode.
UPDATE portfolio_trends
SET recorded_at = COALESCE(recorded_at, trend_end),
    value       = COALESCE(value, end_value, 0)
WHERE recorded_at IS NULL OR value IS NULL;

ALTER TABLE portfolio_trends
    ALTER COLUMN recorded_at SET NOT NULL,
    ALTER COLUMN value SET NOT NULL;

-- Legacy columns the repository does not write.
ALTER TABLE portfolio_trends
    ALTER COLUMN category DROP NOT NULL,
    ALTER COLUMN trend_start DROP NOT NULL,
    ALTER COLUMN trend_end DROP NOT NULL,
    ALTER COLUMN period_count DROP NOT NULL;

-- `record_trend` upserts with
-- `ON CONFLICT (organization_id, building_id, metric_name, recorded_at, period_type)`.
-- building_id is NULL for organization-level trends, so the constraint must
-- treat NULLs as equal for the upsert to hit the existing row (PG15+).
ALTER TABLE portfolio_trends
    DROP CONSTRAINT IF EXISTS unique_portfolio_trend_point;
ALTER TABLE portfolio_trends
    ADD CONSTRAINT unique_portfolio_trend_point
    UNIQUE NULLS NOT DISTINCT (organization_id, building_id, metric_name, recorded_at, period_type);

CREATE INDEX IF NOT EXISTS idx_portfolio_trends_building
    ON portfolio_trends(building_id);
CREATE INDEX IF NOT EXISTS idx_portfolio_trends_metric_recorded
    ON portfolio_trends(organization_id, metric_name, recorded_at);

-- ---------------------------------------------------------------------------
-- property_comparisons
-- ---------------------------------------------------------------------------

ALTER TABLE property_comparisons
    ADD COLUMN IF NOT EXISTS name                    VARCHAR(200),
    ADD COLUMN IF NOT EXISTS description             TEXT,
    ADD COLUMN IF NOT EXISTS building_ids            UUID[],
    ADD COLUMN IF NOT EXISTS comparison_period_start DATE,
    ADD COLUMN IF NOT EXISTS comparison_period_end   DATE,
    ADD COLUMN IF NOT EXISTS metrics_to_compare      TEXT[] NOT NULL DEFAULT '{}',
    ADD COLUMN IF NOT EXISTS comparison_results      JSONB,
    ADD COLUMN IF NOT EXISTS rankings                JSONB,
    ADD COLUMN IF NOT EXISTS is_saved                BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS created_by              UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW();

-- Backfill legacy rows so the non-Option model fields decode.
UPDATE property_comparisons
SET name                    = COALESCE(name, 'Comparison ' || period_start::text),
    building_ids            = COALESCE(building_ids, ARRAY[building_id]),
    comparison_period_start = COALESCE(comparison_period_start, period_start),
    comparison_period_end   = COALESCE(comparison_period_end, period_start)
WHERE name IS NULL
   OR building_ids IS NULL
   OR comparison_period_start IS NULL
   OR comparison_period_end IS NULL;

ALTER TABLE property_comparisons
    ALTER COLUMN name SET NOT NULL,
    ALTER COLUMN building_ids SET NOT NULL,
    ALTER COLUMN comparison_period_start SET NOT NULL,
    ALTER COLUMN comparison_period_end SET NOT NULL;

-- Legacy columns the repository does not write.
ALTER TABLE property_comparisons
    ALTER COLUMN building_id DROP NOT NULL,
    ALTER COLUMN benchmark_id DROP NOT NULL,
    ALTER COLUMN period_type DROP NOT NULL,
    ALTER COLUMN period_start DROP NOT NULL;

CREATE INDEX IF NOT EXISTS idx_property_comp_org_updated
    ON property_comparisons(organization_id, updated_at DESC);

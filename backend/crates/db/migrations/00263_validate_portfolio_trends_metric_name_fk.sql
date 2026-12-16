-- Epic 140: Portfolio Analytics — VALIDATE the catalog FK on
-- portfolio_trends.metric_name.
--
-- 00255 tied `portfolio_trends.metric_name` to `portfolio_metric_catalog`
-- (`portfolio_trends_metric_name_fkey`) and added it `NOT VALID`: the
-- constraint enforces every new insert/update (the catalog is the source of
-- truth) but Postgres never scanned the pre-existing rows. In a long-lived
-- database the constraint therefore sits `convalidated = false`, and legacy
-- free-form `metric_name` values — recorded before the catalog existed — may
-- still violate it. This migration completes the plan: ensure catalog coverage
-- for whatever `metric_name` values are stored, then VALIDATE.
--
-- Plan (task pm-data — validate the NOT VALID FK on portfolio_trends.metric_name):
--   1. Ensure catalog coverage for every metric_name currently stored in
--      portfolio_trends, so `VALIDATE CONSTRAINT` cannot fail on orphan rows.
--   2. `VALIDATE CONSTRAINT` to flip the FK to validated.
--
-- Live-data note: this migration was authored in a cloud runner with no access
-- to any populated database, so the exact set of legacy free-form metric_name
-- values could not be queried up front. Rather than guess a canonical
-- remapping (which could silently rewrite genuinely-distinct metrics), step 1
-- is fully data-driven: any metric_name present in portfolio_trends but absent
-- from the catalog is registered as an INACTIVE placeholder catalog entry.
-- This is non-destructive (no trend row is deleted or rewritten), guarantees
-- VALIDATE succeeds in every environment, and keeps the auto-registered metrics
-- out of pickers (`is_active = false`) and out of category-scoped queries
-- (`category IS NULL`) until an operator reclassifies or remaps them. On a
-- fresh database portfolio_trends is empty, so step 1 inserts nothing and
-- VALIDATE is a trivial no-op.
--
-- PRE-REQ for operators who DO know their legacy vocabulary: remap values to
-- their canonical catalog keys BEFORE this migration runs, e.g.
--     UPDATE portfolio_trends SET metric_name = 'occupancy_rate'
--      WHERE metric_name = '<legacy alias>';
-- Any values left unmapped are preserved verbatim by the catch-all below.

-- ---------------------------------------------------------------------------
-- 1. Register orphan metric_name values as inactive catalog placeholders.
-- ---------------------------------------------------------------------------
-- unit = 'count' with is_monetary = false satisfies
-- portfolio_metric_catalog_monetary_unit_chk (count is not a monetary unit),
-- and category = NULL keeps these out of benchmark-category-scoped reads.
INSERT INTO portfolio_metric_catalog
    (metric_name, display_name, description, category, unit,
     is_monetary, default_period_type, is_higher_better, is_active)
SELECT DISTINCT
    t.metric_name,
    initcap(replace(t.metric_name, '_', ' ')),
    'Auto-registered from existing portfolio_trends data by migration 00263 so '
        || 'the metric_name catalog FK could be validated. Review and reclassify '
        || '(unit / category / monetary flag) or remap to a canonical metric, '
        || 'then activate.',
    NULL::benchmark_category,
    'count'::portfolio_metric_unit,
    false,
    'monthly'::aggregation_period,
    NULL::boolean,
    false
FROM portfolio_trends t
LEFT JOIN portfolio_metric_catalog c ON c.metric_name = t.metric_name
WHERE c.metric_name IS NULL
ON CONFLICT (metric_name) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 2. Validate the FK. Every metric_name in portfolio_trends is now guaranteed
--    to resolve against the catalog, so the full-table scan cannot fail.
--    Validating an already-validated constraint is a cheap no-op, so this is
--    idempotent on re-apply.
-- ---------------------------------------------------------------------------
ALTER TABLE portfolio_trends
    VALIDATE CONSTRAINT portfolio_trends_metric_name_fkey;

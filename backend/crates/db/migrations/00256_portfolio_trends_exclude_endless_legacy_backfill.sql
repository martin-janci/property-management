-- Forward correction for the 00252 portfolio_trends reconcile backfill.
--
-- 00252 is already applied in long-lived databases, so it is immutable: a
-- forward migration corrects the data it left rather than editing 00252
-- (which would break the migrator checksum and force a DB reset everywhere).
--
-- Backfill semantics (task pm-data-portfolio-trends-backfill-semantics):
-- the legacy rows are 00091 trend-ANALYSIS aggregates (trend_start..trend_end
-- with start/end/min/max/avg_value), a coarser grain than the new
-- per-recorded_at point model (one scalar `value` per date). 00252 backfilled
-- them with `value = COALESCE(value, end_value, 0)`, which fabricated a `0`
-- reading for exactly the legacy rows whose `end_value` was NULL — rows that
-- carry no scalar that can honestly become `value`. That `0` is wrong in three
-- ways: `get_trends` returns the fabricated 0 as a genuine data point;
-- `record_trend` picks it up as a real `previous_value` baseline (and the
-- `prev == 0` branch then silently reports change_pct = 0 for the next real
-- reading); and `value = 0` is indistinguishable from a legitimately-zero KPI
-- (e.g. 0% occupancy).
--
-- Such rows cannot be represented in the new grain, so EXCLUDE them (delete)
-- rather than surface an invented value. A legacy row is identified by having
-- its legacy analysis window populated (`trend_end IS NOT NULL`); new-grain
-- rows written by `record_trend` leave the legacy columns NULL. Legacy rows
-- that DO carry a real `end_value` were backfilled as `value = end_value` and
-- are left untouched here. The delete is idempotent: on a fresh database the
-- rows do not exist yet when this runs, and re-running removes nothing more.
DELETE FROM portfolio_trends
WHERE trend_end IS NOT NULL   -- a legacy 00091 trend-analysis row
  AND end_value IS NULL;      -- with no scalar to honestly represent

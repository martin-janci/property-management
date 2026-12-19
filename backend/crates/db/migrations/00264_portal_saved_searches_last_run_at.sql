-- Split the saved-search alert worker's cadence clock from its content watermark.
--
-- Background (Story 16.3 / #983, tech-lead watermark-semantics finding):
-- `portal_saved_searches.last_matched_at` carried TWO meanings at once:
--
--   1. CONTENT WATERMARK — `find_new_matches` scans `published_at > last_matched_at`,
--      so this timestamp is the boundary of "listings already considered".
--   2. CADENCE CLOCK — `is_due` tested the alert_frequency window against this same
--      column ("have 24h/7d elapsed since the last run?").
--
-- Those two meanings conflict. To keep cadence working, a due run that found
-- nothing new still advanced the single column to `now()` — but `now()` is
-- strictly later than the match query's MVCC snapshot, so any listing published
-- in the gap between the snapshot and `now()` landed with
-- `published_at <= last_matched_at` and was stepped over on the next run. Silent,
-- race-induced data loss.
--
-- The fix separates the two. `last_matched_at` becomes a PURE content watermark
-- (only ever advanced to a proven-scanned `published_at` boundary, never `now()`
-- except on first-sighting baseline), and this new `last_run_at` column carries
-- the cadence clock (stamped `now()` on every due run, match or no match). This
-- mirrors the established `last_run_at` cadence convention already used by
-- report_schedules, workflows, and automation_rules.
--
-- `portal_saved_searches` is NOT RLS-gated (it is app-scoped by user_id on the
-- request path and read cross-user in the worker's global-read context), so no
-- RLS policy change is required for this additive column.

ALTER TABLE portal_saved_searches
    ADD COLUMN last_run_at TIMESTAMPTZ;  -- cadence clock: when the worker last ran a match pass

COMMENT ON COLUMN portal_saved_searches.last_matched_at IS
    'Content watermark: the newest listing published_at the alert worker has scanned up to. Only ever advances to a captured boundary (never now(), except the first-sighting baseline). Drives find_new_matches (published_at > last_matched_at).';
COMMENT ON COLUMN portal_saved_searches.last_run_at IS
    'Cadence clock: when the alert worker last ran a match pass for this search. Stamped now() on every due run (match or not). Drives the alert_frequency is_due() check. Kept separate from last_matched_at so cadence can restart without dragging the content watermark forward (which would race-drop listings).';

-- Backfill: existing searches ran their last pass at last_matched_at, so seed the
-- cadence clock from it. Searches that never matched (last_matched_at IS NULL) keep
-- last_run_at NULL and are treated as first-sighting by the worker.
UPDATE portal_saved_searches
SET last_run_at = last_matched_at
WHERE last_run_at IS NULL;

-- The worker lists alertable searches ordered by the cadence clock (least-recently
-- run first, within a LIMIT). A partial index on the cadence column keeps that
-- ordering cheap as the alertable set grows.
CREATE INDEX idx_portal_saved_searches_cadence
    ON portal_saved_searches (last_run_at NULLS FIRST)
    WHERE alerts_enabled = true;

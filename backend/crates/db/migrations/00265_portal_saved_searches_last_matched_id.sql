-- Persist the id half of the saved-search alert keyset watermark.
--
-- Background (Story 16.3 / #983, keyset-tie finding — follow-up to migration
-- 00264): the alert worker drains a saved search's match window in capped
-- batches and resumes from the newest captured row. The resume cursor must be
-- the full `(published_at, id)` tuple, not `published_at` alone — when more than
-- `match_limit` listings share a single `published_at`, a `published_at`-only
-- cursor advances the boundary to that shared timestamp `T` and the resume
-- predicate `published_at > T` silently steps over every remaining tied row
-- (cap-induced data loss, the #983 shape re-triggered by a timestamp tie).
--
-- `find_new_matches` and `SavedSearchAlertWorker` already resume on the tuple,
-- threading the id component through the IN-MEMORY drain cursor. But the DB
-- watermark stored only `last_matched_at` (the timestamp), so a crash that landed
-- exactly on a mid-tie-group boundary resumed with the id half lost (`after_id`
-- NULL) and could re-skip that tie group's tail on the next run.
--
-- This additive column stores the id half of the watermark so the content cursor
-- is the persisted `(last_matched_at, last_matched_id)` tuple end to end. The
-- worker advances both fields together (atomically with the alert enqueue) and
-- seeds the next run's keyset cursor from both. NULL (the default, and the value
-- for searches that have never captured a boundary) collapses the resume
-- predicate to `published_at > last_matched_at` — the pre-tuple behaviour, which
-- is correct for a window with no in-flight tie boundary. No backfill is needed:
-- existing searches resume at their `last_matched_at` with `after_id` NULL,
-- exactly as before this column existed.
--
-- `portal_saved_searches` is NOT RLS-gated (app-scoped by user_id on the request
-- path, read cross-user in the worker's global-read context), so no RLS policy
-- change is required for this additive column.

ALTER TABLE portal_saved_searches
    ADD COLUMN last_matched_id UUID;  -- id half of the (published_at, id) keyset watermark

COMMENT ON COLUMN portal_saved_searches.last_matched_id IS
    'Id half of the alert content watermark. Together with last_matched_at it forms the (published_at, id) keyset cursor find_new_matches resumes on, so a drain that crashes mid-tie-group (many listings sharing one published_at) resumes on the full tuple instead of re-skipping the tie group tail. NULL (never-captured / pre-migration) collapses the resume to published_at > last_matched_at.';

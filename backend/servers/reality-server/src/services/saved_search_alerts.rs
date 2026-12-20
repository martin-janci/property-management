//! Saved-search alert matching engine — Story 16.3 (issue #983).
//!
//! Before this worker, saved-search matching only ran on demand
//! (`POST /saved-searches/{id}/run`); nothing iterated alert-enabled searches
//! against newly published listings, so "new listing matches your search →
//! you're notified" was unimplemented. This background worker periodically:
//!
//! 1. opens a connection in **global-read** RLS context (so it can see
//!    published listings across all orgs — the same context the public portal
//!    request path uses),
//! 2. for each alert-enabled saved search, finds listings published since the
//!    search's `last_matched_at` **content watermark** that match its criteria,
//!    3. enqueues a pending row in `search_alert_queue` and advances the
//!    watermark (`last_matched_at`, `match_count`) and the cadence clock
//!    (`last_run_at`).
//!
//! On a search's first sighting (no watermark) it only sets the watermark — it
//! does not alert on the entire back-catalogue.
//!
//! ## Two timestamps: content watermark vs cadence clock (migration 00264)
//!
//! `last_matched_at` and `last_run_at` mean two different things and must not be
//! conflated (that conflation was a silent data-loss race — the watermark-semantics
//! finding):
//!
//! - **`last_matched_at` — content watermark.** The newest listing `published_at`
//!   already considered. The match query pages `published_at > last_matched_at`.
//!   It only ever advances to a *captured* boundary (the newest `published_at` a
//!   scan actually returned), never to `now()`. `now()` is strictly later than the
//!   match query's MVCC snapshot, so stamping the watermark with it would step over
//!   any listing published between the snapshot and `now()` — never alerting on it.
//!   (The one exception is the first-sighting baseline, which deliberately starts
//!   "now" to skip the back-catalogue.)
//! - **`last_run_at` — cadence clock.** When the worker last ran a due match pass.
//!   Stamped `now()` on *every* due run, match or not. Drives the `alert_frequency`
//!   window (`is_due`): `instant` every poll, `daily` at most once per 24 h,
//!   `weekly` once per 7 days. An unrecognised frequency falls back to daily.
//!
//! Keeping them separate lets a no-match run restart its cadence window (so a
//! daily search doesn't rescan every poll) WITHOUT dragging the content watermark
//! forward past unscanned listings.
//!
//! ## Deployment: single-instance only (no multi-replica coordination)
//!
//! This worker holds **no lock, lease, or leader election** — `run_once` lists
//! alertable searches and processes them with plain reads + per-search advance
//! transactions. It is therefore safe to run on **exactly one** reality-server
//! instance. If two or more replicas run it concurrently they will each list the
//! same due searches, each enqueue alerts, and each advance the watermark — so an
//! owner gets **duplicate alerts** and the watermark leapfrogs (one replica's
//! advance hides matches from another mid-scan). The per-search advance is atomic
//! against itself, but there is no cross-replica mutual exclusion.
//!
//! In a multi-replica deployment, enable the worker on a single instance (set
//! `SAVED_SEARCH_ALERT_ENABLED=false` on the others), or front it with a leader
//! election / `pg_advisory_lock` before scaling out. A future multi-replica
//! story should add a `SELECT … FOR UPDATE SKIP LOCKED` claim per search or a
//! session-level advisory lock around `run_once` (cf. the `pg_advisory_xact_lock`
//! already used by `routes::compare`).
//!
//! Delivery (#983): queued rows are surfaced to the owning portal user as an
//! in-app feed via `GET /api/v1/saved-searches/alerts` (+ `…/{id}/read` and
//! `…/read-all`) — see `routes::saved_searches`. reality-server has no email
//! transport, so in-app pull is the delivery channel; an email/push drainer off
//! the same queue remains a future follow-up.
//!
//! Favorite price-drop / back-on-market delivery now lives in
//! [`crate::services::favorite_alerts`] because those reads must run in an
//! explicit per-org RLS loop rather than the global-read context used here.

use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use db::models::PublicListingQuery;
use db::{repositories::RealityPortalRepository, DbPool};
use tokio::time::interval;
use tracing::Instrument;
use uuid::Uuid;

/// Safety cap on how many capped batches a single search is drained in one poll
/// pass, bounding one run to `MAX_CATCHUP_BATCHES * match_limit` listings. If a
/// backlog is deeper than that, the watermark is left at the last committed
/// boundary so the next poll resumes draining it — nothing is lost.
const MAX_CATCHUP_BATCHES: usize = 50;

/// What to do with a saved search's watermark after one match batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BatchOutcome {
    /// Fewer than `match_limit` rows came back: the window is fully drained.
    /// Advance the watermark to `now()` (restart the cadence window) and stop.
    Drained,
    /// The batch filled the cap: more matches may remain. Keep draining, resuming
    /// from the newest captured row's **`(published_at, id)` keyset cursor** — not
    /// `published_at` alone. The id component is what lets the resume scan walk
    /// *through* a group of rows sharing one `published_at`: a `published_at`-only
    /// boundary + `published_at > boundary` resume silently steps over every tied
    /// row past the cap (the same cap-induced data-loss shape #983 fixed, just
    /// triggered by a timestamp tie). Advancing to `now()` here is the original
    /// cap-induced data-loss bug.
    Truncated {
        boundary_published_at: DateTime<Utc>,
        boundary_id: Uuid,
    },
}

/// Decide a batch's outcome from how many rows came back versus the cap.
///
/// `newest` is the newest captured listing — the last element of the
/// `(published_at, id)` ASC-ordered batch as `(id, published_at)` — or `None`
/// when the batch is empty. A batch is `Truncated` only when it filled the cap
/// *and* has a boundary to resume from; everything else is `Drained`. Kept pure
/// so it is unit-testable without a DB.
fn classify_batch(
    returned: usize,
    match_limit: i64,
    newest: Option<(Uuid, DateTime<Utc>)>,
) -> BatchOutcome {
    match newest {
        Some((id, published_at)) if returned as i64 >= match_limit => BatchOutcome::Truncated {
            boundary_published_at: published_at,
            boundary_id: id,
        },
        _ => BatchOutcome::Drained,
    }
}

/// Minimum spacing between match runs for a saved search's `alert_frequency`.
/// Unknown/missing frequencies fall back to `daily` (the create-time default).
fn min_match_interval(frequency: &str) -> ChronoDuration {
    match frequency {
        "instant" => ChronoDuration::zero(),
        "weekly" => ChronoDuration::weeks(1),
        _ => ChronoDuration::days(1),
    }
}

/// Whether a saved search is due for a match run given its cadence clock
/// (`last_run_at`) and the current time. A search that has never run (first
/// sighting, `None`) is always due — the worker uses that run to establish the
/// content watermark without alerting on history.
///
/// Keyed on `last_run_at` (the cadence clock), NOT `last_matched_at` (the content
/// watermark) — see the module docs. A no-match run still advances `last_run_at`,
/// so cadence throttles correctly even when the watermark stays put.
fn is_due(frequency: &str, last_run_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    match last_run_at {
        None => true,
        Some(last) => now - last >= min_match_interval(frequency),
    }
}

/// Configuration for the saved-search alert worker.
#[derive(Debug, Clone)]
pub struct SavedSearchAlertConfig {
    pub enabled: bool,
    pub poll_interval_secs: u64,
    /// Max matching listings recorded per search per run (alert payload cap).
    pub match_limit: i64,
}

impl Default for SavedSearchAlertConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_interval_secs: 3600,
            match_limit: 100,
        }
    }
}

impl SavedSearchAlertConfig {
    /// Build from environment:
    /// - `SAVED_SEARCH_ALERT_ENABLED` (default `true`)
    /// - `SAVED_SEARCH_ALERT_INTERVAL_SECS` (default `3600`)
    pub fn from_env() -> Self {
        let default = Self::default();
        let enabled = std::env::var("SAVED_SEARCH_ALERT_ENABLED")
            .map(|v| v != "false" && v != "0")
            .unwrap_or(default.enabled);
        let poll_interval_secs = std::env::var("SAVED_SEARCH_ALERT_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default.poll_interval_secs);
        Self {
            enabled,
            poll_interval_secs,
            ..default
        }
    }
}

/// Background worker that matches alert-enabled saved searches against newly
/// published listings and enqueues alerts.
pub struct SavedSearchAlertWorker {
    db: DbPool,
    repo: RealityPortalRepository,
    config: SavedSearchAlertConfig,
}

impl SavedSearchAlertWorker {
    pub fn new(db: DbPool, config: SavedSearchAlertConfig) -> Self {
        let repo = RealityPortalRepository::new(db.clone());
        Self { db, repo, config }
    }

    /// Spawn the background task and return its `JoinHandle`.
    pub fn start(self) -> tokio::task::JoinHandle<()> {
        let poll_secs = self.config.poll_interval_secs;
        // Supervised, not a bare `tokio::spawn`: `main.rs` drops this handle, so
        // a panic in the poll loop would otherwise silently kill the worker for
        // the process lifetime. `spawn_alert_worker` catches + logs + restarts.
        let worker = std::sync::Arc::new(self);
        super::spawn_alert_worker("bg.saved_search_alerts", move || {
            let worker = std::sync::Arc::clone(&worker);
            async move {
                if !worker.config.enabled {
                    tracing::info!("[#983] SavedSearchAlertWorker disabled — not starting");
                    return;
                }
                tracing::info!(
                    poll_interval_secs = worker.config.poll_interval_secs,
                    "[#983] SavedSearchAlertWorker started"
                );
                let mut ticker = interval(Duration::from_secs(worker.config.poll_interval_secs));
                loop {
                    ticker.tick().await;
                    worker.run_once().await;
                }
            }
            .instrument(tracing::info_span!(
                "bg.saved_search_alerts",
                poll_secs = poll_secs
            ))
        })
    }

    /// One matching pass over all alert-enabled saved searches.
    async fn run_once(&self) {
        // A dedicated connection in global-read context: lets the matching query
        // see published listings across orgs. The pool's after_release hook
        // clears the context when the connection is returned.
        let mut conn = match self.db.acquire().await {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(error = %e, "[#983] could not acquire DB connection");
                return;
            }
        };
        if let Err(e) = db::tenant_context::set_global_read_context(&mut *conn, true).await {
            tracing::error!(error = %e, "[#983] failed to set global-read context");
            return;
        }

        let searches = match self.repo.list_alertable_saved_searches(&mut *conn).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(error = %e, "[#983] failed to list alertable saved searches");
                return;
            }
        };

        let now = Utc::now();
        let mut queued = 0usize;
        for search in searches {
            // First sighting: establish the watermark, don't alert on history.
            let Some(since) = search.last_matched_at else {
                if let Err(e) = self.repo.establish_saved_search_watermark(search.id).await {
                    tracing::warn!(id = %search.id, error = %e, "[#983] failed to establish first-sighting watermark; will retry next run");
                }
                continue;
            };

            // Cadence: skip searches whose alert_frequency window hasn't elapsed
            // since their last RUN (`last_run_at`, not the content watermark —
            // migration 00264). `instant` is always due.
            if !is_due(&search.alert_frequency, search.last_run_at, now) {
                continue;
            }

            let query: PublicListingQuery = match serde_json::from_value(search.criteria.clone()) {
                Ok(q) => q,
                Err(e) => {
                    tracing::warn!(id = %search.id, error = %e, "[#983] unparseable saved-search criteria; skipping");
                    continue;
                }
            };

            // Drain the match window in keyset-paginated batches. Each scan is
            // capped at `match_limit`; a FULL batch means more matches may remain
            // newer than the one we just captured. The pre-fix worker ran a
            // single capped scan and then advanced the watermark to `now()`, so a
            // window with more than `match_limit` matches had everything past the
            // first batch silently dropped (cap-induced data loss). Now EVERY
            // advance — full batch, final partial batch, or no-match run — anchors
            // the content watermark to a captured `published_at` (or leaves it
            // untouched when nothing matched), never `now()`, so no listing is
            // raced past. Cadence is carried by `last_run_at`, stamped on every
            // advance / no-match run, so the frequency window still restarts.
            //
            // Each batch's enqueue + watermark advance commits atomically (same
            // #983 contract as before): a failed advance rolls its enqueue back,
            // and because the watermark only ever moves forward to a *captured*
            // boundary, a crash mid-drain resumes from the last committed batch
            // with no duplicate and no loss.
            // Keyset cursor is the `(published_at, id)` tuple of the last captured
            // row, not `published_at` alone. The id component is what keeps the
            // drain correct when more than `match_limit` matches share a single
            // `published_at`: resuming on the tuple walks through the tie group
            // instead of `published_at > boundary` skipping its remainder.
            //
            // Both halves are persisted (`last_matched_at` + `last_matched_id`,
            // migration 00265), so the cursor seeds from the DB watermark. A crash
            // that committed a batch landing exactly on a mid-tie-group boundary
            // resumes on the full `(last_matched_at, last_matched_id)` tuple and
            // walks through the tie group's tail rather than re-skipping it. A
            // never-captured search (`last_matched_id` NULL) seeds `after_id` None,
            // collapsing the first scan to `published_at > since`.
            let mut cursor_ts = since;
            let mut cursor_id: Option<Uuid> = search.last_matched_id;
            let mut batch_no = 0usize;
            loop {
                let matches = match self
                    .repo
                    .find_new_matches(
                        &mut *conn,
                        &query,
                        Some(cursor_ts),
                        cursor_id,
                        self.config.match_limit,
                    )
                    .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!(id = %search.id, error = %e, "[#983] match query failed; leaving watermark in place to retry next run");
                        break;
                    }
                };

                let ids: Vec<Uuid> = matches.iter().map(|(id, _)| *id).collect();
                let newest = matches.last().copied();

                match classify_batch(matches.len(), self.config.match_limit, newest) {
                    BatchOutcome::Drained => {
                        // Final batch for this window. Two sub-cases:
                        match newest {
                            // Partial batch WITH matches: enqueue them and advance
                            // the content watermark to the newest captured
                            // published_at — never now() (that would race-drop
                            // listings published after the query snapshot). The
                            // cadence clock is stamped inside the same advance.
                            Some((boundary_id, boundary)) => {
                                match self
                                    .repo
                                    .enqueue_and_advance_saved_search_to(
                                        search.id,
                                        search.user_id,
                                        &ids,
                                        boundary,
                                        Some(boundary_id),
                                    )
                                    .await
                                {
                                    Ok(()) => queued += 1,
                                    Err(e) => {
                                        tracing::warn!(id = %search.id, error = %e, "[#983] failed to enqueue alert / advance watermark; leaving watermark in place to retry next run");
                                    }
                                }
                            }
                            // Nothing new this run: bump ONLY the cadence clock
                            // (last_run_at) so the frequency window restarts, and
                            // leave the content watermark where it is — advancing
                            // it to now() here is the dual-meaning race.
                            None => {
                                if let Err(e) = self.repo.mark_saved_search_run(search.id).await {
                                    tracing::warn!(id = %search.id, error = %e, "[#983] failed to advance cadence clock; will retry next run");
                                }
                            }
                        }
                        break;
                    }
                    BatchOutcome::Truncated {
                        boundary_published_at,
                        boundary_id,
                    } => {
                        // A full batch — enqueue it and advance only to the newest
                        // captured listing so the next scan picks up the rest. Both
                        // halves of the keyset cursor are persisted (migration
                        // 00265: `last_matched_at` + `last_matched_id`) and thread
                        // the next `find_new_matches` scan so tied `published_at`
                        // rows past the cap are not skipped, in-run or after a
                        // crash that resumes from the committed boundary.
                        match self
                            .repo
                            .enqueue_and_advance_saved_search_to(
                                search.id,
                                search.user_id,
                                &ids,
                                boundary_published_at,
                                Some(boundary_id),
                            )
                            .await
                        {
                            Ok(()) => queued += 1,
                            Err(e) => {
                                tracing::warn!(id = %search.id, error = %e, "[#983] failed to enqueue alert / advance watermark; leaving watermark in place to retry next run");
                                break;
                            }
                        }
                        cursor_ts = boundary_published_at;
                        cursor_id = Some(boundary_id);
                        batch_no += 1;
                        if batch_no >= MAX_CATCHUP_BATCHES {
                            tracing::warn!(
                                id = %search.id,
                                batches = batch_no,
                                "[#983] saved-search match backlog exceeds per-pass catch-up cap; \
                                 watermark advanced to last captured boundary — remaining matches \
                                 drain on the next poll (not dropped)"
                            );
                            break;
                        }
                    }
                }
            }
        }

        if queued > 0 {
            tracing::info!(
                searches_alerted = queued,
                "[#983] saved-search alerts queued"
            );
        }
    }
}

#[cfg(test)]
mod cadence_tests {
    use super::{is_due, min_match_interval};
    use chrono::{Duration as ChronoDuration, TimeZone, Utc};

    #[test]
    fn unknown_frequency_falls_back_to_daily() {
        assert_eq!(min_match_interval("instant"), ChronoDuration::zero());
        assert_eq!(min_match_interval("daily"), ChronoDuration::days(1));
        assert_eq!(min_match_interval("weekly"), ChronoDuration::weeks(1));
        // Anything unrecognised (or an empty/garbled value) behaves like daily.
        assert_eq!(min_match_interval("hourly"), ChronoDuration::days(1));
        assert_eq!(min_match_interval(""), ChronoDuration::days(1));
    }

    #[test]
    fn first_sighting_is_always_due() {
        let now = Utc.with_ymd_and_hms(2026, 6, 25, 12, 0, 0).unwrap();
        assert!(is_due("daily", None, now));
        assert!(is_due("weekly", None, now));
        assert!(is_due("instant", None, now));
    }

    #[test]
    fn instant_is_due_on_every_poll() {
        let now = Utc.with_ymd_and_hms(2026, 6, 25, 12, 0, 0).unwrap();
        // Even one second after the last run, an instant search is due.
        let last = now - ChronoDuration::seconds(1);
        assert!(is_due("instant", Some(last), now));
        assert!(is_due("instant", Some(now), now));
    }

    #[test]
    fn daily_throttles_within_24h_and_releases_after() {
        let now = Utc.with_ymd_and_hms(2026, 6, 25, 12, 0, 0).unwrap();
        // 23h59m since last run -> not yet due.
        assert!(!is_due(
            "daily",
            Some(now - ChronoDuration::hours(23) - ChronoDuration::minutes(59)),
            now
        ));
        // Exactly 24h -> due (boundary inclusive).
        assert!(is_due("daily", Some(now - ChronoDuration::hours(24)), now));
        // Well past the window -> due.
        assert!(is_due("daily", Some(now - ChronoDuration::days(3)), now));
    }

    #[test]
    fn weekly_throttles_within_7d_and_releases_after() {
        let now = Utc.with_ymd_and_hms(2026, 6, 25, 12, 0, 0).unwrap();
        // 6 days since last run -> not yet due (a daily-spaced poll must not fire).
        assert!(!is_due("weekly", Some(now - ChronoDuration::days(6)), now));
        // Exactly 7 days -> due.
        assert!(is_due("weekly", Some(now - ChronoDuration::days(7)), now));
    }
}

#[cfg(test)]
mod cap_dataloss_tests {
    //! Regression for the cap-induced data loss (this code-review finding).
    //!
    //! The matcher pulls at most `match_limit` listings per query. The pre-fix
    //! worker always advanced the watermark to `now()`, so a window with more
    //! than `match_limit` matches had everything past the first batch silently
    //! dropped. [`classify_batch`] is the pure decision that fixes it: a *full*
    //! batch is `Truncated` (advance only to the newest captured `published_at`
    //! and keep draining), a short batch is `Drained` (advance to `now()`).

    use super::{classify_batch, BatchOutcome};
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    #[test]
    fn full_batch_is_truncated_and_advances_to_the_boundary_not_now() {
        let boundary = Utc.with_ymd_and_hms(2026, 6, 25, 12, 0, 0).unwrap();
        let id = Uuid::from_u128(1);
        // Exactly the cap -> there may be more; must NOT be treated as drained
        // (advancing to now() here is precisely the silent-drop bug). The boundary
        // carries the id so the resume scan keysets on (published_at, id).
        assert_eq!(
            classify_batch(100, 100, Some((id, boundary))),
            BatchOutcome::Truncated {
                boundary_published_at: boundary,
                boundary_id: id
            },
        );
        // Defensive: a batch somehow larger than the cap is still truncated.
        assert_eq!(
            classify_batch(101, 100, Some((id, boundary))),
            BatchOutcome::Truncated {
                boundary_published_at: boundary,
                boundary_id: id
            },
        );
    }

    #[test]
    fn short_batch_is_fully_drained() {
        let newest = Utc.with_ymd_and_hms(2026, 6, 25, 12, 0, 0).unwrap();
        let id = Uuid::from_u128(1);
        // Fewer than the cap -> the window is exhausted; advance to now() and stop.
        assert_eq!(
            classify_batch(99, 100, Some((id, newest))),
            BatchOutcome::Drained
        );
        assert_eq!(
            classify_batch(1, 100, Some((id, newest))),
            BatchOutcome::Drained
        );
    }

    #[test]
    fn empty_batch_is_drained_even_at_a_zero_or_tiny_cap() {
        // No rows -> no boundary to advance to; always drained (advance to now()).
        assert_eq!(classify_batch(0, 100, None), BatchOutcome::Drained);
        assert_eq!(classify_batch(0, 1, None), BatchOutcome::Drained);
        // A pathological zero cap with no rows must not loop forever: drained.
        assert_eq!(classify_batch(0, 0, None), BatchOutcome::Drained);
    }
}

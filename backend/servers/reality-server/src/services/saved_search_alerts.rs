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
//!    search's `last_matched_at` watermark that match its criteria,
//!    3. enqueues a pending row in `search_alert_queue` and advances the
//!    watermark (`last_matched_at`, `match_count`).
//!
//! On a search's first sighting (no watermark) it only sets the watermark — it
//! does not alert on the entire back-catalogue.
//!
//! Cadence (Story 16.3 follow-up): each search carries an `alert_frequency`
//! (`instant` / `daily` / `weekly`). The worker still polls on a fixed interval,
//! but only *runs matching* for a search once its frequency window has elapsed
//! since the last match run (`last_matched_at`): `instant` every poll, `daily`
//! at most once per 24 h, `weekly` once per 7 days. After a due run the watermark
//! always advances — even when nothing matched — so the next run starts a fresh
//! window (otherwise a no-match daily search would rescan on every poll and the
//! cadence would have no effect). An unrecognised frequency falls back to daily.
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
    /// triggered by a timestamp tie). The DB watermark column stores only
    /// `boundary_published_at`; `boundary_id` lives in the in-memory drain cursor.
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

/// Whether a saved search is due for a match run given its last run watermark and
/// the current time. A search with no watermark (first sighting) is always due —
/// the worker uses that run to establish the watermark without alerting on history.
fn is_due(frequency: &str, last_matched_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    match last_matched_at {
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
                if let Err(e) = self
                    .repo
                    .enqueue_and_advance_saved_search(search.id, search.user_id, &[])
                    .await
                {
                    tracing::warn!(id = %search.id, error = %e, "[#983] failed to establish first-sighting watermark; will retry next run");
                }
                continue;
            };

            // Cadence: skip searches whose alert_frequency window hasn't elapsed
            // since their last match run. `instant` is always due.
            if !is_due(&search.alert_frequency, Some(since), now) {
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
            // first batch silently dropped (cap-induced data loss). Now a full
            // batch advances the watermark only to its newest captured
            // `published_at` and we loop, so every match is eventually delivered.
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
            let mut cursor_ts = since;
            let mut cursor_id: Option<Uuid> = None;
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
                        // Final (partial or empty) batch: enqueue any matches and
                        // advance to now() so the cadence window restarts.
                        match self
                            .repo
                            .enqueue_and_advance_saved_search(search.id, search.user_id, &ids)
                            .await
                        {
                            Ok(()) => {
                                if !ids.is_empty() {
                                    queued += 1;
                                }
                            }
                            Err(e) => {
                                tracing::warn!(id = %search.id, error = %e, "[#983] failed to enqueue alert / advance watermark; leaving watermark in place to retry next run");
                            }
                        }
                        break;
                    }
                    BatchOutcome::Truncated {
                        boundary_published_at,
                        boundary_id,
                    } => {
                        // A full batch — enqueue it and advance only to the newest
                        // captured listing so the next scan picks up the rest. The
                        // DB watermark column stores only the timestamp; the id
                        // component of the keyset cursor is kept in memory and
                        // drives the next `find_new_matches` scan so tied
                        // `published_at` rows past the cap are not skipped.
                        match self
                            .repo
                            .enqueue_and_advance_saved_search_to(
                                search.id,
                                search.user_id,
                                &ids,
                                boundary_published_at,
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

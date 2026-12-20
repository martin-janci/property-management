//! Saved-search alert engine, favorites and saved searches (Stories 16.3, 31.1-31.4).

use super::RealityPortalRepository;
use crate::models::reality_portal::*;
use crate::models::PublicListingQuery;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::{Error as SqlxError, Executor, Postgres, Row};
use uuid::Uuid;

/// Outcome of [`RealityPortalRepository::mark_favorite_alert_read`] (#1852
/// finding-4) — lets the route return idempotent success for an already-read
/// alert instead of a 404, while keeping not-found/not-owned indistinguishable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoriteAlertReadOutcome {
    /// A pending alert was flipped to `sent`.
    Flipped,
    /// The alert exists for the user but was already read (idempotent success).
    AlreadyRead,
    /// No such alert for this user (genuinely absent or not owned).
    NotFound,
}

/// Insert a favorite (`$1` user, `$2` listing, `$3` notes), capturing the
/// listing's current price/status. Shared by `add_favorite` and
/// `add_favorite_capped`.
///
/// SECURITY: only publicly visible listings can be favorited (mirrors
/// compare.rs H4). A draft/withdrawn UUID yields `RowNotFound`, which the
/// route maps to 404.
const INSERT_FAVORITE_SQL: &str = r#"
    INSERT INTO portal_favorites (
        user_id, listing_id, notes, original_price, last_seen_listing_status
    )
    SELECT $1, $2, $3, l.price, l.status
    FROM listings l
    WHERE l.id = $2 AND l.status = 'active'
    RETURNING *
"#;

/// Typed failure of [`RealityPortalRepository::add_favorite_capped`].
#[derive(Debug, thiserror::Error)]
pub enum FavoriteError {
    /// The user already holds the maximum number of favorites.
    /// Route -> `400 Bad Request`.
    #[error("maximum of {max} favorites reached")]
    LimitReached {
        /// The per-user cap that was hit.
        max: i64,
    },
    /// An underlying database error (including `RowNotFound` for a missing listing).
    #[error(transparent)]
    Db(#[from] SqlxError),
}

/// Typed failure of the mutating saved-search repository calls
/// ([`RealityPortalRepository::create_saved_search`],
/// [`RealityPortalRepository::update_saved_search`]).
///
/// The reality-server route layer derives the client HTTP status from the
/// **discriminant** of this enum, never from the `Display`/`Debug` text of a
/// `sqlx::Error`. The previous handlers matched `err.to_string().contains(
/// "maximum")` / `contains("not found")` to pick 400 vs 404 vs 500 — a
/// string-typed status code that silently broke whenever an error message was
/// reworded or a driver upgrade changed its rendering. Matching a variant is
/// stable across copy changes.
#[derive(Debug, thiserror::Error)]
pub enum SavedSearchError {
    /// The user already holds [`MAX_SAVED_SEARCHES_PER_USER`] saved searches.
    /// Route → `400 Bad Request`.
    #[error("maximum of {max} saved searches reached")]
    LimitReached {
        /// The per-user cap that was hit.
        max: i64,
    },
    /// No saved search with the given id is owned by the user.
    /// Route → `404 Not Found`.
    #[error("saved search not found")]
    NotFound,
    /// An underlying database / infrastructure error. Route → `500`.
    #[error(transparent)]
    Db(#[from] SqlxError),
}

/// Maximum saved searches a single portal user may hold. Enforced by
/// [`RealityPortalRepository::create_saved_search`]; exceeding it yields
/// [`SavedSearchError::LimitReached`] (client `400`).
pub const MAX_SAVED_SEARCHES_PER_USER: i64 = 50;

impl RealityPortalRepository {
    // ========================================================================
    // Saved-search alert engine (Story 16.3, issue #983)
    //
    // These run on a caller-supplied connection so the background worker can
    // set the global-read RLS context (`set_global_read_context`) once and
    // read published listings across all orgs on the same connection.
    // `portal_saved_searches` and `search_alert_queue` are not RLS-gated.
    // ========================================================================

    /// All alert-enabled saved searches, least-recently-run first.
    ///
    /// Ordered by the cadence clock (`last_run_at`), not the content watermark
    /// (`last_matched_at`), since migration 00264 split the two: the worker wants
    /// to process the searches that are most overdue for a run first, and
    /// never-run searches (`NULLS FIRST`) ahead of them. Backed by
    /// `idx_portal_saved_searches_cadence`.
    pub async fn list_alertable_saved_searches<'e, E>(
        &self,
        executor: E,
    ) -> Result<Vec<PortalSavedSearch>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query_as::<_, PortalSavedSearch>(
            r#"
            SELECT * FROM portal_saved_searches
            WHERE alerts_enabled = true
            ORDER BY last_run_at ASC NULLS FIRST
            LIMIT 5000
            "#,
        )
        .fetch_all(executor)
        .await
    }

    /// Published listings matching a saved search's criteria as `(id,
    /// published_at)` pairs, keyset-paginated on the `(published_at, id)` cursor
    /// `(since, after_id)` and capped at `limit`, ordered **`(published_at, id)`
    /// ASC** (oldest unseen first, with `id` as the deterministic tiebreak).
    /// Mirrors the public `search_listings` filter set so on-demand and alert
    /// matching agree. Requires the executor's connection to be in global-read
    /// context to see cross-org published rows.
    ///
    /// ## Why the cursor is the `(published_at, id)` tuple, not `published_at`
    ///
    /// The alert worker caps each scan at `limit` to bound the alert payload and
    /// then resumes from the newest captured row. The original form returned only
    /// `id`s ordered `published_at DESC` and advanced the watermark to `now()`, so
    /// a window deeper than `limit` had everything past the first batch stepped
    /// over and **never alerted** — a silent, cap-induced data loss.
    ///
    /// Returning `published_at` per row and resuming on it fixed the deep-window
    /// case, but a `published_at`-only cursor (`ORDER BY published_at ASC`, resume
    /// `published_at > boundary`) still loses data when **more than `limit`
    /// listings share a single `published_at`**: a capped scan advances the
    /// boundary to that shared timestamp `T` and `published_at > T` then skips the
    /// remaining tied rows (and the order within a tie group is non-deterministic
    /// to boot). Keying on the full `(published_at, id)` tuple — resume predicate
    /// `(published_at, id) > (since, after_id)`, matching `ORDER BY` — walks
    /// *through* a tie group in a stable total order, so every match is eventually
    /// delivered. On the first scan of a window `after_id` is `None`, collapsing
    /// the predicate to `published_at > since`. The last element of a full batch is
    /// the next `(published_at, id)` boundary.
    ///
    /// The id half of the cursor is persisted alongside the timestamp watermark
    /// (`last_matched_id`, migration 00265) so a crash mid-drain — even one that
    /// lands exactly on a mid-tie-group boundary — resumes on the full tuple and
    /// does not re-skip the tie group's tail.
    pub async fn find_new_matches<'e, E>(
        &self,
        executor: E,
        q: &PublicListingQuery,
        since: Option<DateTime<Utc>>,
        after_id: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<(Uuid, DateTime<Utc>)>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        // Keyset cursor is the `(published_at, id)` tuple:
        //   (l.published_at, l.id) > ($12, $14)
        // expressed as `published_at > $12 OR (published_at = $12 AND id > $14)`.
        // On the first scan of a window `after_id` is NULL ($14 IS NULL), so the
        // tie branch collapses and the predicate is a plain `published_at > since`
        // — rows strictly after the watermark. On a resume scan `after_id` carries
        // the last captured id, so the tie branch walks *through* rows sharing the
        // boundary `published_at` instead of skipping them. `ORDER BY` matches the
        // cursor exactly, giving a stable total order the keyset can page on.
        sqlx::query_as::<_, (Uuid, DateTime<Utc>)>(
            r#"
            SELECT l.id, l.published_at
            FROM listings l
            WHERE l.status = 'active'
                AND l.published_at IS NOT NULL
                AND ($1::text IS NULL OR l.title ILIKE '%' || $1 || '%' OR l.description ILIKE '%' || $1 || '%' OR l.city ILIKE '%' || $1 || '%')
                AND ($2::text IS NULL OR l.property_type = $2)
                AND ($3::text IS NULL OR l.transaction_type = $3)
                AND ($4::bigint IS NULL OR l.price >= $4)
                AND ($5::bigint IS NULL OR l.price <= $5)
                AND ($6::int IS NULL OR l.size_sqm >= $6)
                AND ($7::int IS NULL OR l.size_sqm <= $7)
                AND ($8::int IS NULL OR l.rooms >= $8)
                AND ($9::int IS NULL OR l.rooms <= $9)
                AND ($10::text IS NULL OR l.city ILIKE '%' || $10 || '%')
                AND ($11::text IS NULL OR l.country = $11)
                AND (
                    $12::timestamptz IS NULL
                    OR l.published_at > $12
                    OR (l.published_at = $12 AND $14::uuid IS NOT NULL AND l.id > $14)
                )
            ORDER BY l.published_at ASC, l.id ASC
            LIMIT $13
            "#,
        )
        .bind(&q.q)
        .bind(&q.property_type)
        .bind(&q.transaction_type)
        .bind(q.price_min)
        .bind(q.price_max)
        .bind(q.area_min)
        .bind(q.area_max)
        .bind(q.rooms_min)
        .bind(q.rooms_max)
        .bind(&q.city)
        .bind(&q.country)
        .bind(since)
        .bind(limit)
        .bind(after_id)
        .fetch_all(executor)
        .await
    }

    /// Enqueue a pending alert for later delivery.
    pub async fn enqueue_search_alert<'e, E>(
        &self,
        executor: E,
        saved_search_id: Uuid,
        user_id: Uuid,
        listing_ids: &[Uuid],
        alert_type: &str,
    ) -> Result<(), SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query(
            r#"
            INSERT INTO search_alert_queue
                (saved_search_id, user_id, matching_listing_ids, alert_type, status)
            VALUES ($1, $2, $3, $4, 'pending')
            "#,
        )
        .bind(saved_search_id)
        .bind(user_id)
        .bind(listing_ids)
        .bind(alert_type)
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Advance a saved search's content watermark (`last_matched_at`) to an
    /// **explicit** `matched_at` — always the newest *captured* listing's
    /// `published_at`, never `now()` — while stamping the cadence clock
    /// (`last_run_at = now()`) and adding `new_matches` to `match_count`.
    ///
    /// Anchoring the watermark to the captured boundary rather than `now()` is
    /// the watermark-race fix (migration 00264 + the watermark-semantics finding):
    /// `now()` is strictly later than the match query's MVCC snapshot, so
    /// advancing there steps over any listing published in the gap between the
    /// snapshot and `now()` (both the single-batch race and the cap-induced loss).
    /// Advancing only to a row the scan actually saw means the next scan
    /// (`published_at > matched_at`) re-covers that gap. `last_run_at` separately
    /// carries cadence, so the `alert_frequency` window still restarts.
    ///
    /// `match_count` is `bigint` (i64) — see migration 00232 / #2814; the
    /// pre-widening `int4` could overflow near `i32::MAX` and wedge the search
    /// once the advance became atomic (a failed advance rolls the enqueue back).
    pub async fn mark_saved_search_matched_at<'e, E>(
        &self,
        executor: E,
        id: Uuid,
        new_matches: i64,
        matched_at: DateTime<Utc>,
        matched_id: Option<Uuid>,
    ) -> Result<(), SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        // `last_matched_id` (migration 00265) is the id half of the
        // `(published_at, id)` keyset watermark. Advancing it together with
        // `last_matched_at` keeps the persisted cursor a full tuple, so a crash
        // mid-tie-group resumes on `(matched_at, matched_id)` instead of losing
        // the id half and re-skipping the tie group's tail.
        sqlx::query(
            r#"
            UPDATE portal_saved_searches
            SET last_matched_at = $3,
                last_matched_id = $4,
                last_run_at = now(),
                match_count = match_count + $2,
                updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(id)
        .bind(new_matches)
        .bind(matched_at)
        .bind(matched_id)
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Establish a saved search's content watermark on its **first sighting** by
    /// the alert worker: stamp both `last_matched_at` (the content watermark) and
    /// `last_run_at` (the cadence clock) to `now()` without enqueuing anything, so
    /// matching starts from "now" rather than alerting on the entire
    /// back-catalogue.
    ///
    /// This is the ONE place `last_matched_at` is set to `now()` — a deliberate
    /// baseline, not a scan boundary. Every subsequent advance anchors the
    /// watermark to a captured `published_at` via [`mark_saved_search_matched_at`]
    /// / [`enqueue_and_advance_saved_search_to`].
    pub async fn establish_saved_search_watermark(&self, id: Uuid) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE portal_saved_searches
            SET last_matched_at = now(),
                last_matched_id = NULL,
                last_run_at = now(),
                updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Record that the alert worker ran a due match pass that found **nothing
    /// new**: bump only the cadence clock (`last_run_at = now()`), leaving the
    /// content watermark (`last_matched_at`) untouched.
    ///
    /// Splitting cadence from the watermark (migration 00264) is what fixes the
    /// dual-meaning race. A no-match `daily`/`weekly` run must restart its
    /// frequency window so it doesn't rescan on every poll — but it must NOT
    /// advance the content watermark to `now()`, which would step over listings
    /// published between the match query's snapshot and `now()` (silent loss).
    /// `last_run_at` carries the cadence; `last_matched_at` carries only
    /// proven-scanned content.
    pub async fn mark_saved_search_run(&self, id: Uuid) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE portal_saved_searches
            SET last_run_at = now(),
                updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Atomically enqueue a saved-search alert (when `listing_ids` is non-empty)
    /// **and** advance the search's content watermark to `watermark` — the newest
    /// captured listing's `published_at` — while stamping the cadence clock, all
    /// in a single transaction.
    ///
    /// #983 finding: the alert worker used to enqueue and then advance the
    /// watermark as two separate autocommitted statements, discarding the
    /// advance's error with `let _ = …`. When the enqueue succeeded but the
    /// advance failed, the alert stayed `pending` in the queue while the
    /// watermark never moved — so the next due run re-found the same listings
    /// and enqueued a *duplicate* alert. Binding both writes to one transaction
    /// makes the outcome all-or-nothing: a failed advance rolls the enqueue back,
    /// leaving no orphaned queue row, so the next run retries the same window
    /// without re-sending. The caller propagates the error (logs it) instead of
    /// swallowing it, and only treats the run as delivered on `Ok`.
    ///
    /// `portal_saved_searches` and `search_alert_queue` are not RLS-gated, so
    /// this runs on a plain pool connection without a tenant/global-read context.
    ///
    /// `watermark` / `watermark_id` are ALWAYS the newest captured
    /// `(published_at, id)` (never `now()`), whether the batch filled the
    /// `match_limit` cap (more may remain — the next scan keyset-paginates
    /// `(published_at, id) > (watermark, watermark_id)`) or was the final partial
    /// batch for the window. Persisting both halves (migration 00265) means a
    /// crash mid-drain — even one on a mid-tie-group boundary — resumes from the
    /// last committed tuple boundary with no duplicate and no loss.
    /// A due run that captured no matches uses [`mark_saved_search_run`] instead
    /// (cadence only, watermark untouched).
    ///
    /// [`mark_saved_search_run`]: RealityPortalRepository::mark_saved_search_run
    pub async fn enqueue_and_advance_saved_search_to(
        &self,
        saved_search_id: Uuid,
        user_id: Uuid,
        listing_ids: &[Uuid],
        watermark: DateTime<Utc>,
        watermark_id: Option<Uuid>,
    ) -> Result<(), SqlxError> {
        let mut tx = self.pool.begin().await?;
        // Enqueue first, then advance — same ordering as the (now-atomic) worker.
        if !listing_ids.is_empty() {
            self.enqueue_search_alert(
                &mut *tx,
                saved_search_id,
                user_id,
                listing_ids,
                "new_listing",
            )
            .await?;
        }
        let new_matches = listing_ids.len() as i64;
        // Advance the full `(published_at, id)` keyset watermark atomically with
        // the enqueue (migration 00265): `watermark` is the newest captured
        // `published_at` and `watermark_id` its row id, so a crash before the next
        // batch resumes on the whole tuple.
        self.mark_saved_search_matched_at(
            &mut *tx,
            saved_search_id,
            new_matches,
            watermark,
            watermark_id,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Saved-search alert delivery (in-app feed for the matching engine above).
    //
    // `search_alert_queue` is app-scoped by `user_id` (not RLS-gated), so these
    // run on the request-path pool and scope every statement by the owning user
    // — a portal user can only read/ack their own alerts (no IDOR).
    // ------------------------------------------------------------------------

    /// A portal user's saved-search alerts, newest first, each joined to the
    /// originating saved search's name.
    pub async fn get_search_alerts(
        &self,
        user_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SavedSearchAlert>, SqlxError> {
        sqlx::query_as::<_, SavedSearchAlert>(
            r#"
            SELECT
                q.id,
                q.saved_search_id,
                s.name AS saved_search_name,
                q.matching_listing_ids,
                q.alert_type,
                q.status,
                q.created_at,
                q.processed_at
            FROM search_alert_queue q
            JOIN portal_saved_searches s ON s.id = q.saved_search_id
            WHERE q.user_id = $1
            ORDER BY q.created_at DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(user_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    /// Count a user's undelivered (`pending`) alerts — for an unread badge.
    pub async fn count_pending_search_alerts(&self, user_id: Uuid) -> Result<i64, SqlxError> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM search_alert_queue WHERE user_id = $1 AND status = 'pending'",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Mark one alert delivered (`pending` → `sent`), scoped to the owner.
    /// Returns `true` when a row was updated (owned and still pending); `false`
    /// when not found / owned by another user — the route returns 404, so a
    /// cross-user id is indistinguishable from "not found" (no IDOR).
    pub async fn mark_search_alert_read(&self, id: Uuid, user_id: Uuid) -> Result<bool, SqlxError> {
        let res = sqlx::query(
            r#"
            UPDATE search_alert_queue
            SET status = 'sent', processed_at = NOW()
            WHERE id = $1 AND user_id = $2 AND status = 'pending'
            "#,
        )
        .bind(id)
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Mark all of a user's pending alerts delivered. Returns the count updated.
    pub async fn mark_all_search_alerts_read(&self, user_id: Uuid) -> Result<u64, SqlxError> {
        let res = sqlx::query(
            r#"
            UPDATE search_alert_queue
            SET status = 'sent', processed_at = NOW()
            WHERE user_id = $1 AND status = 'pending'
            "#,
        )
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    // ------------------------------------------------------------------------
    // Saved-search alert transport drainer (BIT-139, Epic 16).
    //
    // The email/push drainer delivers alerts out-of-band and tracks its own
    // progress via `notified_at` / `notify_attempts` (migration 00195), kept
    // separate from the `status` column owned by the in-app read channel above.
    // It runs service-role (no `app.current_user_id`); `search_alert_queue`,
    // `portal_saved_searches`, and `users` are not RLS-gated, so it sees every
    // tenant's pending alerts — that breadth is the whole point of a drainer and
    // is why each row carries its own owner's contact details.
    // ------------------------------------------------------------------------

    /// Fetch alerts the transport drainer has not yet delivered, oldest first.
    ///
    /// Returns rows with `notified_at IS NULL` whose `notify_attempts` are still
    /// under `max_attempts`, joined to the saved-search name and the recipient's
    /// contact details. Rows that have exhausted their attempt budget are left
    /// behind so one undeliverable alert can't wedge the queue.
    pub async fn list_undelivered_search_alerts(
        &self,
        limit: i64,
        max_attempts: i32,
    ) -> Result<Vec<UndeliveredSearchAlert>, SqlxError> {
        sqlx::query_as::<_, UndeliveredSearchAlert>(
            r#"
            SELECT
                q.id,
                q.saved_search_id,
                q.user_id,
                s.name           AS saved_search_name,
                q.matching_listing_ids,
                q.alert_type,
                u.email          AS recipient_email,
                u.name           AS recipient_name,
                u.locale         AS recipient_locale
            FROM search_alert_queue q
            JOIN portal_saved_searches s ON s.id = q.saved_search_id
            JOIN users u ON u.id = q.user_id
            WHERE q.notified_at IS NULL
              AND q.notify_attempts < $2
            ORDER BY q.created_at ASC
            LIMIT $1
            "#,
        )
        .bind(limit)
        .bind(max_attempts)
        .fetch_all(&self.pool)
        .await
    }

    /// Mark an alert delivered by the transport drainer (`notified_at = now()`).
    /// Idempotent: a row already notified is left untouched. Does **not** touch
    /// `status`, so the in-app unread badge is unaffected.
    pub async fn mark_search_alert_notified(&self, id: Uuid) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE search_alert_queue
            SET notified_at = NOW()
            WHERE id = $1 AND notified_at IS NULL
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Record a failed transport-delivery attempt (`notify_attempts += 1`).
    /// Once the count reaches the drainer's budget the row drops out of
    /// [`list_undelivered_search_alerts`] and is no longer retried.
    pub async fn record_search_alert_notify_failure(&self, id: Uuid) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE search_alert_queue
            SET notify_attempts = notify_attempts + 1
            WHERE id = $1 AND notified_at IS NULL
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // ========================================================================
    // Portal Favorites (Story 31.1, 31.4)
    // ========================================================================

    /// Add listing to favorites with price tracking.
    pub async fn add_favorite(
        &self,
        user_id: Uuid,
        listing_id: Uuid,
        notes: Option<String>,
    ) -> Result<PortalFavorite, SqlxError> {
        sqlx::query_as::<_, PortalFavorite>(INSERT_FAVORITE_SQL)
            .bind(user_id)
            .bind(listing_id)
            .bind(&notes)
            .fetch_one(&self.pool)
            .await
    }

    /// Add a listing to favorites, enforcing a per-user cap of `max` atomically.
    pub async fn add_favorite_capped(
        &self,
        user_id: Uuid,
        listing_id: Uuid,
        notes: Option<String>,
        max: i64,
    ) -> Result<PortalFavorite, FavoriteError> {
        // Serialise concurrent adds for this user: a transaction-scoped advisory
        // lock makes the COUNT and the INSERT atomic with respect to other
        // capped adds (released automatically on commit/rollback).
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('portal_favorites:' || $1::text, 0))",
        )
        .bind(user_id.to_string())
        .execute(&mut *tx)
        .await?;

        let (existing,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM portal_favorites WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&mut *tx)
                .await?;
        if existing >= max {
            return Err(FavoriteError::LimitReached { max });
        }

        let favorite = sqlx::query_as::<_, PortalFavorite>(INSERT_FAVORITE_SQL)
            .bind(user_id)
            .bind(listing_id)
            .bind(&notes)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(favorite)
    }

    /// Get favorites with listing details and price change info.
    pub async fn get_favorites_with_listings(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<PortalFavoriteWithListing>, SqlxError> {
        let rows = sqlx::query(
            r#"
            SELECT
                pf.id,
                pf.listing_id,
                l.title,
                -- SECURITY: once a listing leaves the public surface, stop
                -- exposing its live price/photo (mirrors compare.rs H4). The
                -- row is kept so the user still sees it was sold/withdrawn,
                -- with the price frozen at the value captured on add.
                CASE WHEN l.status = 'active' THEN l.price
                     ELSE COALESCE(pf.original_price, l.price) END as current_price,
                pf.original_price,
                l.currency,
                l.city,
                l.property_type,
                l.transaction_type,
                CASE WHEN l.status = 'active' THEN
                    (SELECT url FROM listing_photos lp WHERE lp.listing_id = l.id ORDER BY display_order LIMIT 1)
                END as photo_url,
                l.status,
                pf.price_alert_enabled,
                pf.created_at
            FROM portal_favorites pf
            JOIN listings l ON l.id = pf.listing_id
            WHERE pf.user_id = $1
              -- Drafts were never (or are no longer) public: never surface them.
              AND l.status <> 'draft'
            ORDER BY pf.created_at DESC
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        let favorites = rows
            .iter()
            .map(|row| {
                let current_price: Decimal = row.get("current_price");
                let original_price: Option<Decimal> = row.get("original_price");
                let price_changed = original_price
                    .map(|op| op != current_price)
                    .unwrap_or(false);
                let price_change_percentage = original_price.and_then(|op| {
                    if op != Decimal::ZERO && price_changed {
                        Some(((current_price - op) / op * Decimal::from(100)).round_dp(2))
                    } else {
                        None
                    }
                });

                PortalFavoriteWithListing {
                    id: row.get("id"),
                    listing_id: row.get("listing_id"),
                    title: row.get("title"),
                    current_price,
                    original_price,
                    currency: row.get("currency"),
                    city: row.get("city"),
                    property_type: row.get("property_type"),
                    transaction_type: row.get("transaction_type"),
                    photo_url: row.get("photo_url"),
                    status: row.get("status"),
                    price_changed,
                    price_change_percentage,
                    price_alert_enabled: row.get("price_alert_enabled"),
                    created_at: row.get("created_at"),
                }
            })
            .collect();

        Ok(favorites)
    }

    /// Lean projection of the caller's favorited listing IDs (newest first).
    ///
    /// Serves the hot `GET /api/v1/favorites/ids` hydration path, which only
    /// needs the IDs. It previously called [`Self::get_favorites_with_listings`],
    /// which JOINs the full `listings` row AND runs a correlated
    /// `(SELECT url FROM listing_photos … LIMIT 1)` *per favorite* — a
    /// read-amplification / N+1 where N price/photo lookups and a wide
    /// projection were all discarded except `listing_id`.
    ///
    /// This query returns the identical ID set and order as the full fetch
    /// (same `listings` JOIN, same `status <> 'draft'` visibility filter, same
    /// `created_at DESC` order) but projects only `pf.listing_id` and drops the
    /// per-row photo subquery. The JOIN + draft filter are load-bearing — a
    /// naive `SELECT listing_id FROM portal_favorites` would leak draft or
    /// hard-deleted listing IDs that the public surface must never expose.
    pub async fn get_favorite_listing_ids(&self, user_id: Uuid) -> Result<Vec<Uuid>, SqlxError> {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            SELECT pf.listing_id
            FROM portal_favorites pf
            JOIN listings l ON l.id = pf.listing_id
            WHERE pf.user_id = $1
              AND l.status <> 'draft'
            ORDER BY pf.created_at DESC
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
    }

    /// Update favorite (notes, price alert settings).
    pub async fn update_favorite(
        &self,
        user_id: Uuid,
        listing_id: Uuid,
        data: UpdatePortalFavorite,
    ) -> Result<PortalFavorite, SqlxError> {
        sqlx::query_as::<_, PortalFavorite>(
            r#"
            UPDATE portal_favorites SET
                notes = COALESCE($3, notes),
                price_alert_enabled = COALESCE($4, price_alert_enabled)
            WHERE user_id = $1 AND listing_id = $2
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(listing_id)
        .bind(&data.notes)
        .bind(data.price_alert_enabled)
        .fetch_one(&self.pool)
        .await
    }

    /// Check whether a user has a given listing in their favorites.
    ///
    /// Single-row existence query — avoids fetching the entire favorites
    /// collection just to test membership (functional bug at large N where
    /// list endpoints cap results).
    pub async fn is_favorite(&self, user_id: Uuid, listing_id: Uuid) -> Result<bool, SqlxError> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM portal_favorites WHERE user_id = $1 AND listing_id = $2)",
        )
        .bind(user_id)
        .bind(listing_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    /// Remove listing from favorites.
    pub async fn remove_favorite(
        &self,
        user_id: Uuid,
        listing_id: Uuid,
    ) -> Result<bool, SqlxError> {
        let result =
            sqlx::query("DELETE FROM portal_favorites WHERE user_id = $1 AND listing_id = $2")
                .bind(user_id)
                .bind(listing_id)
                .execute(&self.pool)
                .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Get price change alerts for favorites.
    pub async fn get_price_change_alerts(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<PriceChangeAlert>, SqlxError> {
        sqlx::query_as::<_, PriceChangeAlert>(
            r#"
            SELECT
                l.id as listing_id,
                l.title,
                lph.old_price,
                lph.new_price,
                lph.currency,
                lph.change_percentage,
                lph.changed_at
            FROM portal_favorites pf
            JOIN listings l ON l.id = pf.listing_id
            JOIN listing_price_history lph ON lph.listing_id = l.id
            WHERE pf.user_id = $1
              AND pf.price_alert_enabled = true
              AND lph.changed_at > COALESCE(pf.last_price_alert_at, pf.created_at)
            ORDER BY lph.changed_at DESC
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
    }

    /// List organization IDs that own listings. Workers use this to establish
    /// an explicit org-scoped RLS loop instead of bypassing FORCE RLS.
    pub async fn list_listing_org_ids(&self) -> Result<Vec<Uuid>, SqlxError> {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            SELECT DISTINCT organization_id
            FROM listings
            WHERE organization_id IS NOT NULL
            ORDER BY organization_id
            "#,
        )
        .fetch_all(&self.pool)
        .await
    }

    // ------------------------------------------------------------------------
    // Favorite alert worker — set-based batch enqueue + watermark (#1852).
    //
    // These replace the per-candidate list→enqueue→watermark loop the worker
    // ran (one INSERT + one UPDATE *per favorite*, an N+1 over an unbounded
    // result set). Each is a single set-based statement, so `run_once` does a
    // constant 4 queries per org regardless of how many favorites changed.
    //
    // Ordering matters: the enqueue reads the pre-update watermark state, so the
    // worker MUST call `enqueue_*` before `advance_*_watermarks` for the same
    // path. `ON CONFLICT DO NOTHING` keeps *crash re-runs* idempotent if the
    // worker dies between the two statements.
    //
    // Snapshot consistency is NOT optional (#1999 finding-1): the advance
    // re-derives its working set (`MAX(changed_at)` / current status) over the
    // live tables, independently of what the enqueue actually inserted. A row
    // committed by a concurrent writer *between* the two statements would be
    // missed by the enqueue yet swept past the watermark by the advance, and
    // its alert would be dropped forever. The caller MUST therefore run each
    // enqueue+advance pair in a single `REPEATABLE READ` (or stricter)
    // transaction so both statements read one MVCC snapshot — see
    // `FavoriteAlertWorker::run_price_path` / `run_status_path`.
    //
    // (Runtime `sqlx::query`, not the compile-time macros — see the module-level
    // note on the repo-wide convention.)
    // ------------------------------------------------------------------------

    /// Enqueue a `price_change` alert for every favorite whose listing has a
    /// price-history change newer than the favorite's watermark, in one
    /// statement. Returns the number of newly-queued alerts. Org-scoped via the
    /// caller's RLS context.
    pub async fn enqueue_pending_favorite_price_alerts<'e, E>(
        &self,
        executor: E,
    ) -> Result<u64, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        let res = sqlx::query(
            r#"
            INSERT INTO favorite_alert_queue (
                favorite_id, user_id, listing_id, alert_type,
                old_price, new_price, currency, change_percentage, source_changed_at
            )
            SELECT
                pf.id, pf.user_id, l.id, 'price_change',
                lph.old_price, lph.new_price, lph.currency, lph.change_percentage, lph.changed_at
            FROM portal_favorites pf
            JOIN listings l ON l.id = pf.listing_id
            JOIN listing_price_history lph ON lph.listing_id = l.id
            WHERE pf.price_alert_enabled = true
              AND lph.changed_at > COALESCE(pf.last_price_alert_at, pf.created_at)
            ON CONFLICT DO NOTHING
            "#,
        )
        .execute(executor)
        .await?;
        Ok(res.rows_affected())
    }

    /// Advance every price-alerting favorite's `last_price_alert_at` watermark to
    /// the newest price change it has now seen, in one statement. Must run AFTER
    /// [`enqueue_pending_favorite_price_alerts`] (which reads the old watermark).
    pub async fn advance_favorite_price_watermarks<'e, E>(
        &self,
        executor: E,
    ) -> Result<(), SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query(
            r#"
            UPDATE portal_favorites pf
            SET last_price_alert_at = sub.max_changed
            FROM (
                SELECT pf2.id, MAX(lph.changed_at) AS max_changed
                FROM portal_favorites pf2
                JOIN listings l ON l.id = pf2.listing_id
                JOIN listing_price_history lph ON lph.listing_id = l.id
                WHERE pf2.price_alert_enabled = true
                  AND lph.changed_at > COALESCE(pf2.last_price_alert_at, pf2.created_at)
                GROUP BY pf2.id
            ) sub
            WHERE pf.id = sub.id
            "#,
        )
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Enqueue a `back_on_market` alert for every favorite whose listing just
    /// became `active` (from a non-active state), in one statement. Returns the
    /// number of newly-queued alerts.
    ///
    /// Opt-out asymmetry (#1852 finding-3): the price path gates on
    /// `pf.price_alert_enabled`, but back-on-market alerts are **intentionally
    /// not opt-out-able** — `portal_favorites` carries only `price_alert_enabled`
    /// (migration 00063), no status-alert flag. A user who muted price alerts on
    /// a favorite still gets the (rarer, higher-signal) "it's available again"
    /// notice. Add a `status_alert_enabled` column + filter here if that should
    /// change.
    ///
    /// Flap dedupe (#1999 finding-3, accepted): `idx_favorite_alert_queue_status_dedupe`
    /// (migration 00194) is unique on
    /// `(favorite_id, alert_type, previous_status, new_status)` for
    /// `back_on_market`. A listing that flaps active→inactive→active with the
    /// *same* before/after status tuple has its second genuine back-on-market
    /// event deduped away. This is intentional for an hourly poll — repeated
    /// identical flaps shouldn't spam the user — not a bug.
    pub async fn enqueue_pending_favorite_status_alerts<'e, E>(
        &self,
        executor: E,
    ) -> Result<u64, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        let res = sqlx::query(
            r#"
            INSERT INTO favorite_alert_queue (
                favorite_id, user_id, listing_id, alert_type, previous_status, new_status
            )
            SELECT
                pf.id, pf.user_id, l.id, 'back_on_market',
                pf.last_seen_listing_status, l.status
            FROM portal_favorites pf
            JOIN listings l ON l.id = pf.listing_id
            WHERE l.status = 'active'
              AND pf.last_seen_listing_status IS DISTINCT FROM 'active'
            ON CONFLICT DO NOTHING
            "#,
        )
        .execute(executor)
        .await?;
        Ok(res.rows_affected())
    }

    /// Snapshot every favorite's `last_seen_listing_status` to its listing's
    /// current status, in one statement (advances ALL changed favorites, not just
    /// the back-on-market ones — matching the prior per-candidate behaviour). Must
    /// run AFTER [`enqueue_pending_favorite_status_alerts`].
    pub async fn advance_favorite_status_watermarks<'e, E>(
        &self,
        executor: E,
    ) -> Result<(), SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query(
            r#"
            UPDATE portal_favorites pf
            SET last_seen_listing_status = l.status
            FROM listings l
            WHERE l.id = pf.listing_id
              AND pf.last_seen_listing_status IS DISTINCT FROM l.status
            "#,
        )
        .execute(executor)
        .await?;
        Ok(())
    }

    /// List a portal user's queued favorite alerts, newest first.
    pub async fn get_favorite_alerts(
        &self,
        user_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<FavoriteAlert>, SqlxError> {
        sqlx::query_as::<_, FavoriteAlert>(
            r#"
            SELECT
                q.id,
                q.favorite_id,
                q.listing_id,
                l.title,
                q.alert_type,
                q.old_price,
                q.new_price,
                q.currency,
                q.change_percentage,
                q.previous_status,
                q.new_status,
                q.status,
                q.created_at,
                q.processed_at
            FROM favorite_alert_queue q
            JOIN listings l ON l.id = q.listing_id
            WHERE q.user_id = $1
            ORDER BY q.created_at DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(user_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    /// Count a user's pending favorite alerts for unread badges.
    pub async fn count_pending_favorite_alerts(&self, user_id: Uuid) -> Result<i64, SqlxError> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM favorite_alert_queue WHERE user_id = $1 AND status = 'pending'",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Mark one favorite alert delivered (`pending` -> `sent`), scoped to the owner.
    /// Mark a single pending favorite alert delivered, distinguishing
    /// already-read from genuinely-absent (#1852 finding-4).
    ///
    /// One round-trip via a CTE: it both counts the rows that exist for the user
    /// (any status) and the rows the UPDATE actually flips (pending → sent), so
    /// the route can return idempotent success for an already-read alert instead
    /// of a surprising 404. not-found and not-owned still collapse to
    /// [`FavoriteAlertReadOutcome::NotFound`] (no existence leak).
    pub async fn mark_favorite_alert_read(
        &self,
        id: Uuid,
        user_id: Uuid,
    ) -> Result<FavoriteAlertReadOutcome, SqlxError> {
        let (exists_count, flipped_count): (i64, i64) = sqlx::query_as(
            r#"
            WITH existing AS (
                SELECT id FROM favorite_alert_queue WHERE id = $1 AND user_id = $2
            ),
            upd AS (
                UPDATE favorite_alert_queue
                SET status = 'sent', processed_at = NOW()
                WHERE id = $1 AND user_id = $2 AND status = 'pending'
                RETURNING id
            )
            SELECT
                (SELECT COUNT(*) FROM existing) AS exists_count,
                (SELECT COUNT(*) FROM upd) AS flipped_count
            "#,
        )
        .bind(id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(if flipped_count > 0 {
            FavoriteAlertReadOutcome::Flipped
        } else if exists_count > 0 {
            FavoriteAlertReadOutcome::AlreadyRead
        } else {
            FavoriteAlertReadOutcome::NotFound
        })
    }

    /// Mark all of a user's pending favorite alerts delivered.
    pub async fn mark_all_favorite_alerts_read(&self, user_id: Uuid) -> Result<u64, SqlxError> {
        let res = sqlx::query(
            r#"
            UPDATE favorite_alert_queue
            SET status = 'sent', processed_at = NOW()
            WHERE user_id = $1 AND status = 'pending'
            "#,
        )
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    // ========================================================================
    // Portal Saved Searches (Story 31.2, 31.3)
    // ========================================================================

    /// Create a saved search.
    ///
    /// Enforces the per-user cap ([`MAX_SAVED_SEARCHES_PER_USER`]) and surfaces
    /// it as the typed [`SavedSearchError::LimitReached`] — the route maps that
    /// discriminant to `400` without inspecting any error text. (The 400 was
    /// always documented in the OpenAPI surface; before this it relied on a
    /// `to_string().contains("maximum")` branch that no query ever triggered.)
    pub async fn create_saved_search(
        &self,
        user_id: Uuid,
        data: CreatePortalSavedSearch,
    ) -> Result<PortalSavedSearch, SavedSearchError> {
        let (existing,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM portal_saved_searches WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await?;
        if existing >= MAX_SAVED_SEARCHES_PER_USER {
            return Err(SavedSearchError::LimitReached {
                max: MAX_SAVED_SEARCHES_PER_USER,
            });
        }

        let search = sqlx::query_as::<_, PortalSavedSearch>(
            r#"
            INSERT INTO portal_saved_searches (user_id, name, criteria, alerts_enabled, alert_frequency)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(&data.name)
        .bind(&data.criteria)
        .bind(data.alerts_enabled)
        .bind(&data.alert_frequency)
        .fetch_one(&self.pool)
        .await?;

        Ok(search)
    }

    /// Get saved searches for a user.
    pub async fn get_saved_searches(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<PortalSavedSearch>, SqlxError> {
        sqlx::query_as::<_, PortalSavedSearch>(
            "SELECT * FROM portal_saved_searches WHERE user_id = $1 ORDER BY created_at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
    }

    /// Get a single saved search by id, scoped to the owning user.
    ///
    /// Single-row query — replaces the previous list-then-filter pattern in
    /// the handlers, which silently 404'd whenever a search wasn't in the
    /// first page of `get_saved_searches`.
    pub async fn get_saved_search_for_user(
        &self,
        id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<PortalSavedSearch>, SqlxError> {
        sqlx::query_as::<_, PortalSavedSearch>(
            "SELECT * FROM portal_saved_searches WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Update a saved search.
    ///
    /// A missing / not-owned row is reported as the typed
    /// [`SavedSearchError::NotFound`] (via `fetch_optional` → `None`) rather
    /// than a bare `sqlx::Error::RowNotFound` the route had to recognise by
    /// `to_string().contains("not found")`. The route maps the discriminant
    /// straight to `404`.
    pub async fn update_saved_search(
        &self,
        id: Uuid,
        user_id: Uuid,
        data: UpdatePortalSavedSearch,
    ) -> Result<PortalSavedSearch, SavedSearchError> {
        sqlx::query_as::<_, PortalSavedSearch>(
            r#"
            UPDATE portal_saved_searches SET
                name = COALESCE($3, name),
                criteria = COALESCE($4, criteria),
                alerts_enabled = COALESCE($5, alerts_enabled),
                alert_frequency = COALESCE($6, alert_frequency),
                updated_at = NOW()
            WHERE id = $1 AND user_id = $2
            RETURNING *
            "#,
        )
        .bind(id)
        .bind(user_id)
        .bind(&data.name)
        .bind(&data.criteria)
        .bind(data.alerts_enabled)
        .bind(&data.alert_frequency)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(SavedSearchError::NotFound)
    }

    /// Delete a saved search.
    pub async fn delete_saved_search(&self, id: Uuid, user_id: Uuid) -> Result<bool, SqlxError> {
        let result =
            sqlx::query("DELETE FROM portal_saved_searches WHERE id = $1 AND user_id = $2")
                .bind(id)
                .bind(user_id)
                .execute(&self.pool)
                .await?;

        Ok(result.rows_affected() > 0)
    }
}

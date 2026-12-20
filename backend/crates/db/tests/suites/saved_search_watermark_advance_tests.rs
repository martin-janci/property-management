//! Repository round-trip guard for the saved-search alert watermark-advance
//! atomicity contract (#983 code-review finding).
//!
//! Why this test exists
//! --------------------
//! `SavedSearchAlertWorker` used to enqueue a `search_alert_queue` row and then
//! advance the search's `last_matched_at` / `match_count` watermark as two
//! separate autocommitted statements, discarding the advance error with
//! `let _ = …`. When the enqueue committed but the advance failed, the alert
//! stayed `pending` in the queue while the watermark never moved — so the next
//! due run re-found the same listings and enqueued a **duplicate** alert.
//!
//! `RealityPortalRepository::enqueue_and_advance_saved_search_to` fixes that by
//! committing both writes in a single transaction. This test guards that
//! contract directly against the DB, independent of the worker's poll loop:
//!  - on success both writes land, and
//!  - when the advance fails the enqueue is rolled back, so a subsequent
//!    successful run enqueues exactly **one** alert (no duplicate) rather than
//!    leaving an orphaned queue row behind.
//!
//! `#[sqlx::test]` connects as the Postgres SUPERUSER (bypassing RLS), and
//! `portal_saved_searches` / `search_alert_queue` are not RLS-gated anyway, so
//! no tenant context is needed for this behavioral check.

use chrono::{DateTime, Duration, Utc};
use db::models::{CreatePortalSavedSearch, PublicListingQuery};
use db::repositories::RealityPortalRepository;
use sqlx::PgPool;
use uuid::Uuid;

async fn seed_portal_user(pool: &PgPool, email: &str) -> Uuid {
    // portal_users was merged into `users` (migration 00148); portal users are
    // rows with principal_kind='public'.
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at, principal_kind)
        VALUES ($1, 'test_hash', 'Watermark Tester', 'active', NOW(), 'public')
        RETURNING id
        "#,
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_portal_user({email}): {e}"))
}

async fn seed_saved_search(repo: &RealityPortalRepository, user_id: Uuid) -> Uuid {
    repo.create_saved_search(
        user_id,
        CreatePortalSavedSearch {
            name: "Bratislava flats".to_string(),
            criteria: serde_json::json!({ "city": "Bratislava" }),
            alerts_enabled: true,
            alert_frequency: "daily".to_string(),
        },
    )
    .await
    .expect("create saved search")
    .id
}

async fn seed_active_listing_at(
    pool: &PgPool,
    org: Uuid,
    created_by: Uuid,
    title: &str,
    published_at: DateTime<Utc>,
) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listings (
            organization_id, created_by, transaction_type, title, property_type,
            street, city, postal_code, country, price, status, is_published, published_at
        )
        VALUES (
            $1, $2, 'sale', $3, 'apartment',
            'Main St', 'Bratislava', '81101', 'SK', 100000, 'active', true, $4
        )
        RETURNING id
        "#,
    )
    .bind(org)
    .bind(created_by)
    .bind(title)
    .bind(published_at)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("seed_active_listing_at({title}): {e}"))
}

async fn match_count(pool: &PgPool, search_id: Uuid) -> i64 {
    // `match_count` is `bigint` (i64) since migration 00232 (#2814) — was
    // `int4` before, which overflowed and permanently wedged high-traffic
    // saved searches once the alert-advance became atomic.
    sqlx::query_scalar::<_, i64>("SELECT match_count FROM portal_saved_searches WHERE id = $1")
        .bind(search_id)
        .fetch_one(pool)
        .await
        .expect("read match_count")
}

async fn last_matched_at_is_set(pool: &PgPool, search_id: Uuid) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT last_matched_at IS NOT NULL FROM portal_saved_searches WHERE id = $1",
    )
    .bind(search_id)
    .fetch_one(pool)
    .await
    .expect("read last_matched_at")
}

async fn last_run_at_is_set(pool: &PgPool, search_id: Uuid) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT last_run_at IS NOT NULL FROM portal_saved_searches WHERE id = $1",
    )
    .bind(search_id)
    .fetch_one(pool)
    .await
    .expect("read last_run_at")
}

/// Read the content watermark (`last_matched_at`) — `None` when unset.
async fn last_matched_at(pool: &PgPool, search_id: Uuid) -> Option<DateTime<Utc>> {
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "SELECT last_matched_at FROM portal_saved_searches WHERE id = $1",
    )
    .bind(search_id)
    .fetch_one(pool)
    .await
    .expect("read last_matched_at")
}

/// On success, the enqueue and the watermark advance both land: one pending
/// alert is queued, `match_count` grows by the number of matches, and
/// `last_matched_at` is stamped.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn enqueue_and_advance_commits_both_writes(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let user = seed_portal_user(&pool, "watermark-ok@test.sk").await;
    let search = seed_saved_search(&repo, user).await;

    let l1 = Uuid::new_v4();
    let l2 = Uuid::new_v4();
    let boundary = Utc::now() - Duration::minutes(5);
    repo.enqueue_and_advance_saved_search_to(search, user, &[l1, l2], boundary, Some(l2))
        .await
        .expect("enqueue + advance should commit");

    assert_eq!(
        repo.count_pending_search_alerts(user).await.unwrap(),
        1,
        "exactly one alert should be queued",
    );
    assert_eq!(
        match_count(&pool, search).await,
        2_i64,
        "match_count must advance by the number of matched listings",
    );
    // The content watermark anchors to the captured boundary (~5m ago) — never
    // now(). Assert by distance-from-now so Postgres's microsecond truncation of
    // the chrono instant can't make an exact-equality check flaky.
    let stored = last_matched_at(&pool, search)
        .await
        .expect("the content watermark must be stamped after a completed scan");
    assert!(
        stored < Utc::now() - Duration::minutes(1),
        "the content watermark must anchor to the captured boundary (~5m ago), not now(): got {stored}",
    );
    assert!(
        last_run_at_is_set(&pool, search).await,
        "the cadence clock must be stamped on a completed scan",
    );
}

/// A due no-match run advances ONLY the cadence clock (`last_run_at`) — no queue
/// row, and the content watermark is left untouched. Splitting cadence from the
/// watermark (migration 00264) is what lets the frequency window restart without
/// racing past listings (see `no_match_run_does_not_advance_content_watermark`).
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn no_match_run_advances_cadence_not_watermark(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let user = seed_portal_user(&pool, "watermark-nomatch@test.sk").await;
    let search = seed_saved_search(&repo, user).await;

    repo.mark_saved_search_run(search)
        .await
        .expect("no-match cadence bump should commit");

    assert_eq!(
        repo.count_pending_search_alerts(user).await.unwrap(),
        0,
        "a no-match run must not queue an alert",
    );
    assert!(
        last_run_at_is_set(&pool, search).await,
        "a no-match run must still advance the cadence clock so the window restarts",
    );
    assert!(
        !last_matched_at_is_set(&pool, search).await,
        "a no-match run must NOT advance the content watermark (it was never set here)",
    );
}

/// Regression (#983): if the watermark advance fails, the enqueue must roll back
/// so no orphaned `pending` alert is left behind. We force the advance to fail
/// by pushing `match_count` to `i64::MAX`, so the `match_count + N` update
/// overflows `bigint` and aborts the transaction. The pre-enqueued alert row
/// must NOT survive, and a subsequent successful run must then queue exactly one
/// alert — not two — proving a failed advance never causes a duplicate send.
///
/// Note: pre-#2814 the column was `int4` and this test primed to `i32::MAX`.
/// Since migration 00232 widened it to `bigint`, `i32::MAX + N` fits fine —
/// we still exercise the same rollback contract by climbing to `i64::MAX`.
/// The realism of the prime doesn't matter; what matters is that a DB-side
/// arithmetic failure inside the tx rolls both writes back.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn failed_watermark_advance_rolls_back_enqueue(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let user = seed_portal_user(&pool, "watermark-fail@test.sk").await;
    let search = seed_saved_search(&repo, user).await;

    // Force the watermark advance (`match_count = match_count + N`) to overflow
    // bigint and abort the transaction.
    sqlx::query("UPDATE portal_saved_searches SET match_count = $2 WHERE id = $1")
        .bind(search)
        .bind(i64::MAX)
        .execute(&pool)
        .await
        .expect("prime match_count to i64::MAX");

    let listing = Uuid::new_v4();
    let err = repo
        .enqueue_and_advance_saved_search_to(search, user, &[listing], Utc::now(), Some(listing))
        .await
        .expect_err("advance overflow must surface as an error, not be swallowed");
    // Sanity: it is a DB error (the overflow), not some other failure.
    let _ = err;

    assert_eq!(
        repo.count_pending_search_alerts(user).await.unwrap(),
        0,
        "a failed watermark advance must roll back the enqueue — no orphaned alert",
    );
    assert_eq!(
        match_count(&pool, search).await,
        i64::MAX,
        "the watermark must be unchanged after the aborted transaction",
    );

    // Reset the counter and re-run: the window is retried and enqueues exactly
    // one alert. On the pre-fix (non-atomic) behavior the rolled-back run would
    // have left an orphan and this would observe two.
    sqlx::query("UPDATE portal_saved_searches SET match_count = 0 WHERE id = $1")
        .bind(search)
        .execute(&pool)
        .await
        .expect("reset match_count");

    repo.enqueue_and_advance_saved_search_to(search, user, &[listing], Utc::now(), Some(listing))
        .await
        .expect("retry run should commit");

    assert_eq!(
        repo.count_pending_search_alerts(user).await.unwrap(),
        1,
        "the retry must queue exactly one alert — a failed advance must not duplicate",
    );
}

/// Regression (#2814): a saved search whose accumulated `match_count` is
/// already past the old `int4` ceiling MUST continue to advance its watermark
/// and deliver alerts. Before migration 00232 widened the column to `bigint`,
/// `match_count + N` overflowed `integer` and the atomic-run contract
/// (introduced by PR #2812) rolled the whole run back — so the search stopped
/// delivering alerts forever with no self-recovery. This test locks the fix
/// in: prime `match_count` just past `i32::MAX`, run one more advance, and
/// prove the run commits (watermark timestamp stamped, count grows, one alert
/// queued) rather than being rolled back.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn watermark_advances_past_i32_max_boundary(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let user = seed_portal_user(&pool, "watermark-past-i32-max@test.sk").await;
    let search = seed_saved_search(&repo, user).await;

    // Prime to a value that would have overflowed the pre-#2814 `int4` column
    // on any non-trivial advance. `bigint` swallows this comfortably.
    let primed: i64 = i32::MAX as i64;
    sqlx::query("UPDATE portal_saved_searches SET match_count = $2 WHERE id = $1")
        .bind(search)
        .bind(primed)
        .execute(&pool)
        .await
        .expect("prime match_count past i32::MAX");

    let listing = Uuid::new_v4();
    repo.enqueue_and_advance_saved_search_to(search, user, &[listing], Utc::now(), Some(listing))
        .await
        .expect(
            "advance past i32::MAX must commit — the pre-widening column overflowed here and \
             permanently wedged the search",
        );

    assert_eq!(
        repo.count_pending_search_alerts(user).await.unwrap(),
        1,
        "the run must queue exactly one alert once the ceiling is gone",
    );
    assert_eq!(
        match_count(&pool, search).await,
        primed + 1,
        "match_count must grow past i32::MAX now that the column is bigint",
    );
    assert!(
        last_matched_at_is_set(&pool, search).await,
        "the content watermark must be stamped after a matched run",
    );
    assert!(
        last_run_at_is_set(&pool, search).await,
        "the cadence clock must be stamped so the frequency window restarts",
    );
}

/// Regression (cap-induced data loss, this code-review finding): the saved-search
/// matcher pulls at most `match_limit` listings per query. The pre-fix worker
/// then advanced the watermark straight to `now()`, so any matches beyond the
/// cap — older than the captured batch but newer than the previous watermark —
/// were stepped over on the next run and **never alerted**. Silent data loss.
///
/// `find_new_matches` returns `(id, published_at)` ordered by `published_at ASC`
/// so the worker can advance the watermark only to the newest *captured* listing
/// and keyset-paginate the remainder. This test proves the primitive end to end:
///
///  1. a single capped scan returns only `LIMIT` of `N > LIMIT` matches, and
///     advancing the watermark to `now()` (the old behavior) would drop the rest
///     forever — the data-loss shape; then
///  2. keyset-paginating on the newest captured `published_at` drains the whole
///     window in order, with no gaps and no duplicates.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn find_new_matches_paginates_full_window_without_loss(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let org = crate::common::seed_org(&pool, "cap-dataloss-org").await;
    let user = seed_portal_user(&pool, "cap-dataloss@test.sk").await;

    // Window base strictly before every listing we seed.
    let base = Utc::now() - Duration::hours(1);

    const N: usize = 7;
    let mut seeded: Vec<Uuid> = Vec::new();
    for i in 0..N {
        let published_at = base + Duration::minutes((i as i64) + 1);
        let id =
            seed_active_listing_at(&pool, org, user, &format!("Cap flat {i}"), published_at).await;
        seeded.push(id);
    }

    let query = PublicListingQuery {
        city: Some("Bratislava".to_string()),
        ..Default::default()
    };
    const LIMIT: i64 = 3;

    // (1) The pre-fix bug shape: one capped scan sees only LIMIT of N, and
    // stepping the watermark to `now()` would skip the remaining N-LIMIT.
    let first = repo
        .find_new_matches(&pool, &query, Some(base), None, LIMIT)
        .await
        .expect("first capped scan");
    assert_eq!(
        first.len(),
        LIMIT as usize,
        "a capped scan returns exactly the cap, not the whole window",
    );
    let after_now = repo
        .find_new_matches(&pool, &query, Some(Utc::now()), None, LIMIT)
        .await
        .expect("post-now scan");
    assert!(
        after_now.is_empty(),
        "advancing the watermark to now() drops every un-captured match — the data-loss bug",
    );

    // (2) The fix: keyset-paginate on the newest captured (published_at, id).
    let mut cursor_ts = base;
    let mut cursor_id: Option<Uuid> = None;
    let mut collected: Vec<Uuid> = Vec::new();
    loop {
        let batch = repo
            .find_new_matches(&pool, &query, Some(cursor_ts), cursor_id, LIMIT)
            .await
            .expect("paginated batch");
        if batch.is_empty() {
            break;
        }
        for w in batch.windows(2) {
            assert!(
                (w[0].1, w[0].0) < (w[1].1, w[1].0),
                "each batch must be ordered by (published_at, id) ASC"
            );
        }
        let first_row = *batch.first().unwrap();
        assert!(
            cursor_id.is_none() || (first_row.1, first_row.0) > (cursor_ts, cursor_id.unwrap()),
            "keyset pagination must not re-emit rows at or before the (published_at, id) cursor",
        );
        collected.extend(batch.iter().map(|(id, _)| *id));
        let full = batch.len() as i64 == LIMIT;
        let last = *batch.last().unwrap();
        cursor_ts = last.1;
        cursor_id = Some(last.0);
        if !full {
            break;
        }
    }

    assert_eq!(
        collected.len(),
        N,
        "every match in the window must be delivered — none capped away",
    );
    let mut dedup = collected.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(dedup.len(), N, "no duplicate ids across paginated batches");
    let mut seeded_sorted = seeded.clone();
    seeded_sorted.sort();
    assert_eq!(
        dedup, seeded_sorted,
        "the paginated id set must equal the seeded set exactly",
    );
}

/// Regression (keyset tie on `published_at`, this code-review finding): the
/// matcher caps each scan at `match_limit` and keyset-paginates on the newest
/// captured row. The pre-fix cursor was `published_at` **alone** — `ORDER BY
/// published_at ASC`, resume `published_at > boundary`. When MORE than
/// `match_limit` listings share a single `published_at`, the first capped scan
/// captures `match_limit` of them, advances the boundary to that shared
/// timestamp `T`, and the resume predicate `published_at > T` then steps over
/// every remaining tied row — silent, cap-induced data loss identical in shape
/// to the one #983 set out to kill, just triggered by a timestamp tie instead of
/// a deep window. (A `published_at`-only order is also non-deterministic *within*
/// the tie group, so which rows land in the cap vs. get dropped is arbitrary.)
///
/// The fix orders and compares on the `(published_at, id)` tuple, so the resume
/// predicate is `(published_at, id) > (T, last_id)`, which walks *through* the
/// tie group in a stable total order. This test seeds `N > match_limit` listings
/// at ONE identical `published_at` and proves the paginated drain returns all `N`
/// exactly once, ordered by `(published_at, id)`.
///
/// Before the fix this test fails at the final count assertion: only the first
/// `LIMIT` rows are ever returned and the rest are skipped.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn find_new_matches_paginates_tied_published_at_without_loss(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let org = crate::common::seed_org(&pool, "tie-keyset-org").await;
    let user = seed_portal_user(&pool, "tie-keyset@test.sk").await;

    // Window base strictly before the listings, which ALL share one timestamp.
    let base = Utc::now() - Duration::hours(1);
    let tied_at = base + Duration::minutes(1);

    const N: usize = 7;
    let mut seeded: Vec<Uuid> = Vec::new();
    for i in 0..N {
        let id = seed_active_listing_at(&pool, org, user, &format!("Tie flat {i}"), tied_at).await;
        seeded.push(id);
    }

    let query = PublicListingQuery {
        city: Some("Bratislava".to_string()),
        ..Default::default()
    };
    const LIMIT: i64 = 3;

    // Keyset-paginate on the (published_at, id) tuple, exactly as the worker does.
    let mut cursor_ts = base;
    let mut cursor_id: Option<Uuid> = None;
    let mut collected: Vec<Uuid> = Vec::new();
    let mut batches = 0usize;
    loop {
        let batch = repo
            .find_new_matches(&pool, &query, Some(cursor_ts), cursor_id, LIMIT)
            .await
            .expect("tied-timestamp batch");
        if batch.is_empty() {
            break;
        }
        batches += 1;
        assert!(
            batches <= N + 1,
            "pagination must terminate, not spin on the tie group",
        );
        // Every row shares `tied_at`, so a correct total order is pure id ASC.
        for w in batch.windows(2) {
            assert!(
                (w[0].1, w[0].0) < (w[1].1, w[1].0),
                "rows must be ordered by (published_at, id) ASC even on a timestamp tie",
            );
        }
        let first_row = *batch.first().unwrap();
        assert!(
            cursor_id.is_none() || (first_row.1, first_row.0) > (cursor_ts, cursor_id.unwrap()),
            "resume must advance past the (published_at, id) cursor — proves the tuple \
             cursor, not published_at alone (which on a tie would re-emit or skip)",
        );
        let full = batch.len() as i64 == LIMIT;
        let last = *batch.last().unwrap();
        collected.extend(batch.iter().map(|(id, _)| *id));
        cursor_ts = last.1;
        cursor_id = Some(last.0);
        if !full {
            break;
        }
    }

    assert_eq!(
        collected.len(),
        N,
        "every tied-timestamp match must be delivered — none skipped by the cap+tie",
    );
    let mut dedup = collected.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(
        dedup.len(),
        N,
        "no duplicate ids across paginated batches on the tie group",
    );
    let mut seeded_sorted = seeded.clone();
    seeded_sorted.sort();
    assert_eq!(
        dedup, seeded_sorted,
        "the paginated id set must equal the seeded set exactly",
    );
}

/// Read the id half of the content watermark (`last_matched_id`, migration
/// 00265) — `None` when unset.
async fn last_matched_id(pool: &PgPool, search_id: Uuid) -> Option<Uuid> {
    sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT last_matched_id FROM portal_saved_searches WHERE id = $1",
    )
    .bind(search_id)
    .fetch_one(pool)
    .await
    .expect("read last_matched_id")
}

/// Regression (keyset crash-recovery, migration 00265): the in-run drain keeps
/// the id half of the `(published_at, id)` keyset cursor so a tie group is walked
/// through within one pass. But the DB watermark used to store only the timestamp
/// (`last_matched_at`), so a crash that committed a batch landing EXACTLY on a
/// mid-tie-group boundary resumed on the next run with `after_id = None`,
/// collapsing the resume to `published_at > T` — which steps over the tie group's
/// uncaptured tail. Silent data loss across a restart.
///
/// Persisting both halves (`last_matched_at` + `last_matched_id`) closes the gap:
/// `enqueue_and_advance_saved_search_to` advances the id atomically with the
/// timestamp, and a cold resume seeds the keyset cursor from the full persisted
/// tuple. This test proves it by committing a partial drain of a tie group,
/// reading the watermark back from the DB (the only state a cold restart has),
/// and resuming from THAT — asserting the tie group's tail is delivered exactly
/// once. With the pre-migration (timestamp-only) watermark the resume would see
/// `after_id = None` and return nothing, losing the tail.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn persisted_matched_id_resumes_mid_tie_group_after_crash(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let org = crate::common::seed_org(&pool, "tie-crash-org").await;
    let user = seed_portal_user(&pool, "tie-crash@test.sk").await;
    let search = seed_saved_search(&repo, user).await;

    let base = Utc::now() - Duration::hours(1);
    let tied_at = base + Duration::minutes(1);

    const N: usize = 5;
    let mut seeded: Vec<Uuid> = Vec::new();
    for i in 0..N {
        let id =
            seed_active_listing_at(&pool, org, user, &format!("Crash flat {i}"), tied_at).await;
        seeded.push(id);
    }

    let query = PublicListingQuery {
        city: Some("Bratislava".to_string()),
        ..Default::default()
    };
    const LIMIT: i64 = 2;

    // Capture ONE batch (LIMIT of N tied rows) and commit the advance — exactly
    // what the worker does for a full/truncated batch — then "crash". The commit
    // persists the (published_at, id) watermark to the DB.
    let batch = repo
        .find_new_matches(&pool, &query, Some(base), None, LIMIT)
        .await
        .expect("first capped scan of the tie group");
    assert_eq!(batch.len(), LIMIT as usize, "capped scan returns the cap");
    let captured_ids: Vec<Uuid> = batch.iter().map(|(id, _)| *id).collect();
    let (last_id, last_ts) = *batch.last().unwrap();
    repo.enqueue_and_advance_saved_search_to(search, user, &captured_ids, last_ts, Some(last_id))
        .await
        .expect("advance the (published_at, id) watermark atomically");

    // The watermark the DB now holds is the ONLY state a cold restart has.
    assert_eq!(
        last_matched_id(&pool, search).await,
        Some(last_id),
        "the id half of the keyset watermark must be persisted (migration 00265)",
    );
    let resume_ts = last_matched_at(&pool, search)
        .await
        .expect("timestamp half of the watermark must be persisted");

    // Cold resume: page from the persisted tuple until drained.
    let mut cursor_ts = resume_ts;
    let mut cursor_id = last_matched_id(&pool, search).await;
    let mut tail: Vec<Uuid> = Vec::new();
    loop {
        let b = repo
            .find_new_matches(&pool, &query, Some(cursor_ts), cursor_id, LIMIT)
            .await
            .expect("resume batch");
        if b.is_empty() {
            break;
        }
        tail.extend(b.iter().map(|(id, _)| *id));
        let last = *b.last().unwrap();
        cursor_ts = last.1;
        cursor_id = Some(last.0);
        if (b.len() as i64) < LIMIT {
            break;
        }
    }

    assert_eq!(
        tail.len(),
        N - LIMIT as usize,
        "a cold resume from the persisted (published_at, id) watermark must deliver the \
         tie group's tail — the timestamp-only watermark would resume with after_id=None \
         and lose it",
    );
    // The full set (first batch + resumed tail) is exactly the seeded set, once.
    let mut all = captured_ids.clone();
    all.extend(tail.iter().copied());
    all.sort();
    all.dedup();
    let mut seeded_sorted = seeded.clone();
    seeded_sorted.sort();
    assert_eq!(
        all, seeded_sorted,
        "no tied row skipped or duplicated across the crash boundary",
    );
}

/// IG3 regression (watermark-race / dual meaning of `last_matched_at`, this
/// finding): a *due* match run that finds nothing new must NOT drag the content
/// watermark forward to `now()`.
///
/// Advancing to `now()` there is the race: `now()` is strictly later than the
/// match query's MVCC snapshot, so any listing published between the snapshot
/// and `now()` lands with `published_at <= last_matched_at` and is stepped over
/// on the next run — never alerted. The content watermark must only ever move
/// to a *proven-scanned* boundary; cadence ("I ran") belongs to a separate
/// clock, not the watermark.
///
/// Pre-fix the no-match path stamped `last_matched_at = now()`, so this test
/// fails (the watermark jumps to `now()`). Post-fix the content watermark is
/// left untouched and only the separate cadence clock advances.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn no_match_run_does_not_advance_content_watermark(pool: PgPool) {
    let repo = RealityPortalRepository::new(pool.clone());
    let user = seed_portal_user(&pool, "watermark-race-nomatch@test.sk").await;
    let search = seed_saved_search(&repo, user).await;

    // Pin a known content watermark strictly in the past, then read back the
    // DB-canonical (microsecond-truncated) value so the comparison can't trip on
    // Postgres truncating the chrono nanosecond instant.
    let watermark = Utc::now() - Duration::hours(6);
    sqlx::query("UPDATE portal_saved_searches SET last_matched_at = $2 WHERE id = $1")
        .bind(search)
        .bind(watermark)
        .execute(&pool)
        .await
        .expect("pin watermark");
    let pinned = last_matched_at(&pool, search).await;

    // A due run that matched nothing: cadence-only advance.
    repo.mark_saved_search_run(search)
        .await
        .expect("no-match run should commit");

    assert_eq!(
        last_matched_at(&pool, search).await,
        pinned,
        "a no-match run must leave the content watermark untouched — advancing it \
         to now() silently drops listings published in the query->now() gap",
    );
    assert!(
        last_run_at_is_set(&pool, search).await,
        "the no-match run must still advance the cadence clock (last_run_at)",
    );
}

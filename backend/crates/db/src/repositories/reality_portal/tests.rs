//! Cross-realtor IDOR-guard tests for `respond_to_inquiry` (PR #498).
//!
//! These use `#[sqlx::test(migrator = "crate::MIGRATOR")]`, which provisions an
//! ephemeral, fully-migrated database per test (needs `DATABASE_URL`), so they
//! run automatically in CI on the gated Postgres integration lane rather than
//! behind the `#[ignore]`/live-DB (`test_pool`) gate. Each test gets a fresh
//! database, so no inter-test cleanup is needed.

/// Cross-realtor IDOR guard on `respond_to_inquiry`.
///
/// These tests verify that the ownership check added in PR #498 is preserved.
///
/// # What is tested
///
/// 1. `realtor_a_can_respond_to_own_inquiry` — the happy path.
///    Realtor A owns inquiry #1; calling `respond_to_inquiry` with
///    realtor_a's id returns `Ok(Some(_))`.
///
/// 2. `realtor_b_cannot_respond_to_realtor_a_inquiry` — the IDOR guard.
///    Realtor B calls `respond_to_inquiry` with inquiry #1 (owned by A).
///    The method MUST return `Ok(None)`.  If it returns `Ok(Some(_))` the
///    test fails, proving an IDOR regression.
///
/// Both tests also verify that no `inquiry_messages` row is written when
/// ownership fails.
use super::*;
use uuid::Uuid;

/// Seed a minimal user (no org required — portal users live outside orgs).
async fn seed_portal_user(pool: &DbPool, email: &str) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (email, password_hash, name, status, email_verified_at)
        VALUES ($1, 'test_hash', 'Test Realtor', 'active', NOW())
        RETURNING id
        "#,
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .expect("seed portal user")
}

/// Seed a minimal listing owned by `created_by`.
async fn seed_listing(pool: &DbPool, created_by: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listings (
            created_by, portal_owner_id, title, description, property_type, transaction_type,
            price, currency, street, city, postal_code, country, status
        )
        VALUES (
            $1, $1, 'Test Listing', 'desc', 'apartment', 'sale',
            100000, 'EUR', 'Test St 1', 'Bratislava', '81101', 'SK', 'active'
        )
        RETURNING id
        "#,
    )
    .bind(created_by)
    .fetch_one(pool)
    .await
    .expect("seed listing")
}

/// Seed a listing inquiry owned by `realtor_id`.
async fn seed_inquiry(pool: &DbPool, listing_id: Uuid, realtor_id: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listing_inquiries
            (listing_id, realtor_id, name, email, message, inquiry_type, preferred_contact)
        VALUES ($1, $2, 'Inquirer', 'inquirer@test.sk', 'Hello', 'info', 'email')
        RETURNING id
        "#,
    )
    .bind(listing_id)
    .bind(realtor_id)
    .fetch_one(pool)
    .await
    .expect("seed inquiry")
}

/// Seed a `draft` listing owned by `owner` (both `created_by` and
/// `portal_owner_id`). The `portal_get_listing` ownership gate (migration
/// 00186) must reject any other user's read, so a draft is the right fixture
/// for the cross-user draft-exposure regression.
async fn seed_draft_listing(pool: &DbPool, owner: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listings (
            created_by, portal_owner_id, title, description, property_type, transaction_type,
            price, currency, street, city, postal_code, country, status
        )
        VALUES (
            $1, $1, 'Draft Listing', 'secret draft', 'apartment', 'sale',
            100000, 'EUR', 'Draft St 1', 'Bratislava', '81101', 'SK', 'draft'
        )
        RETURNING id
        "#,
    )
    .bind(owner)
    .fetch_one(pool)
    .await
    .expect("seed draft listing")
}

/// Seed a listing inquiry submitted by the buyer `user_id` (the `user_id`
/// column), owned on the realtor axis by `realtor_id`.
async fn seed_buyer_inquiry(
    pool: &DbPool,
    listing_id: Uuid,
    realtor_id: Uuid,
    user_id: Uuid,
) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO listing_inquiries
            (listing_id, realtor_id, user_id, name, email, message, inquiry_type, preferred_contact)
        VALUES ($1, $2, $3, 'Buyer', 'buyer@test.sk', 'Is it available?', 'info', 'email')
        RETURNING id
        "#,
    )
    .bind(listing_id)
    .bind(realtor_id)
    .bind(user_id)
    .fetch_one(pool)
    .await
    .expect("seed buyer inquiry")
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn realtor_a_can_respond_to_own_inquiry(pool: DbPool) {
    let realtor_a = seed_portal_user(&pool, "realtor_a_own@test.sk").await;
    let listing = seed_listing(&pool, realtor_a).await;
    let inquiry_id = seed_inquiry(&pool, listing, realtor_a).await;

    let repo = RealityPortalRepository::new(pool.clone());
    let result = repo
        .respond_to_inquiry(inquiry_id, realtor_a, "Thank you for your interest!")
        .await
        .expect("repo call failed");

    assert!(
        result.is_some(),
        "Realtor A must be able to respond to their own inquiry"
    );
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn realtor_b_cannot_respond_to_realtor_a_inquiry(pool: DbPool) {
    let realtor_a = seed_portal_user(&pool, "realtor_a_idor@test.sk").await;
    let realtor_b = seed_portal_user(&pool, "realtor_b_idor@test.sk").await;
    let listing = seed_listing(&pool, realtor_a).await;
    let inquiry_id = seed_inquiry(&pool, listing, realtor_a).await;

    let repo = RealityPortalRepository::new(pool.clone());

    // Realtor B attempts to respond to realtor A's inquiry (IDOR attempt).
    let result = repo
        .respond_to_inquiry(inquiry_id, realtor_b, "Hijacked response!")
        .await
        .expect("repo call failed");

    assert!(
        result.is_none(),
        "Realtor B MUST NOT be able to respond to Realtor A's inquiry (IDOR)"
    );

    // Verify no message was inserted.
    let msg_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM inquiry_messages WHERE inquiry_id = $1")
            .bind(inquiry_id)
            .fetch_one(&pool)
            .await
            .expect("count query failed");

    assert_eq!(
        msg_count, 0,
        "No inquiry_messages row must be written when ownership check fails"
    );
}

/// Regression: the inquiry-detail path must surface persisted conversation
/// messages instead of the previously hardcoded empty array.
///
/// Reproduces the bug where `get_inquiry` returned `messages: vec![]`
/// unconditionally: a realtor responded to an inquiry (persisting a row in
/// `inquiry_messages`), yet the detail response showed an empty thread.
/// `list_inquiry_messages` — the method the detail handler now calls — must
/// return the persisted message.
#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn list_inquiry_messages_returns_persisted_message(pool: DbPool) {
    let realtor_a = seed_portal_user(&pool, "realtor_a_msgs@test.sk").await;
    let listing = seed_listing(&pool, realtor_a).await;
    let inquiry_id = seed_inquiry(&pool, listing, realtor_a).await;

    let repo = RealityPortalRepository::new(pool.clone());

    // Persist a message on the conversation thread.
    repo.respond_to_inquiry(inquiry_id, realtor_a, "Thanks, viewing on Friday?")
        .await
        .expect("repo call failed")
        .expect("realtor A must be able to respond to own inquiry");

    // The detail handler now loads the thread via this method.
    let messages = repo
        .list_inquiry_messages(inquiry_id)
        .await
        .expect("list_inquiry_messages failed");

    assert_eq!(
        messages.len(),
        1,
        "The persisted message must appear in the inquiry detail thread"
    );
    assert_eq!(messages[0].message, "Thanks, viewing on Friday?");
    assert_eq!(messages[0].sender_type, "realtor");
}

// ===========================================================================
// Cross-user draft-exposure guards (reality-server counterpart of the ppt-web
// `FileDisputePageRoute.crossuser-draft` regression, PR #4132).
//
// The public portal surfaces a user's own unpublished/draft work through two
// id-addressable read paths — a draft *listing* (GET /api/v1/my/listings/{id}
// → `get_portal_listing`) and a submitted *inquiry* thread
// (GET /api/v1/inquiries/mine/{id} → `get_inquiry_for_buyer`). Both must be
// scoped to the calling portal user so that user B can never read user A's
// draft/inquiry by guessing its id. These tests pin that guard at the repo
// layer (the authoritative scoping lives in the SQL / SECURITY DEFINER path).
// ===========================================================================

/// Happy path: a portal owner can read their own draft listing.
#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn owner_can_read_own_draft_listing(pool: DbPool) {
    let owner = seed_portal_user(&pool, "draft_owner_own@test.sk").await;
    let draft_id = seed_draft_listing(&pool, owner).await;

    let repo = RealityPortalRepository::new(pool.clone());
    let listing = repo
        .get_portal_listing(draft_id, owner)
        .await
        .expect("repo call failed");

    assert!(
        listing.is_some(),
        "the draft's owner must be able to read their own draft listing"
    );
    let listing = listing.unwrap();
    assert_eq!(listing.id, draft_id);
    assert_eq!(listing.status, "draft");
}

/// IDOR guard: user B MUST NOT read user A's draft listing by id.
///
/// Regression for the cross-user draft-exposure class — if the
/// `portal_owner_id = p_user_id OR created_by = p_user_id` predicate in
/// `portal_get_listing` (migration 00186) were ever dropped, this read would
/// return `Some(_)` and the test would fail.
#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn cross_user_cannot_read_draft_listing(pool: DbPool) {
    let owner = seed_portal_user(&pool, "draft_owner_idor@test.sk").await;
    let attacker = seed_portal_user(&pool, "draft_attacker_idor@test.sk").await;
    let draft_id = seed_draft_listing(&pool, owner).await;

    let repo = RealityPortalRepository::new(pool.clone());
    let leaked = repo
        .get_portal_listing(draft_id, attacker)
        .await
        .expect("repo call failed");

    assert!(
        leaked.is_none(),
        "user B MUST NOT be able to read user A's draft listing by id (IDOR)"
    );
}

/// Happy path: the submitting buyer can read their own inquiry.
#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn buyer_can_read_own_inquiry(pool: DbPool) {
    let realtor = seed_portal_user(&pool, "inq_realtor_own@test.sk").await;
    let buyer = seed_portal_user(&pool, "inq_buyer_own@test.sk").await;
    let listing = seed_listing(&pool, realtor).await;
    let inquiry_id = seed_buyer_inquiry(&pool, listing, realtor, buyer).await;

    let repo = RealityPortalRepository::new(pool.clone());
    let inquiry = repo
        .get_inquiry_for_buyer(inquiry_id, buyer)
        .await
        .expect("repo call failed");

    assert!(
        inquiry.is_some(),
        "the submitting buyer must be able to read their own inquiry"
    );
    assert_eq!(inquiry.unwrap().id, inquiry_id);
}

/// IDOR guard: buyer B MUST NOT read buyer A's inquiry by id.
///
/// Regression for the cross-user inquiry-exposure class — if the `user_id = $2`
/// predicate in `get_inquiry_for_buyer` were dropped, this read would return
/// `Some(_)` and the test would fail.
#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn cross_user_cannot_read_buyer_inquiry(pool: DbPool) {
    let realtor = seed_portal_user(&pool, "inq_realtor_idor@test.sk").await;
    let buyer_a = seed_portal_user(&pool, "inq_buyer_a_idor@test.sk").await;
    let buyer_b = seed_portal_user(&pool, "inq_buyer_b_idor@test.sk").await;
    let listing = seed_listing(&pool, realtor).await;
    let inquiry_id = seed_buyer_inquiry(&pool, listing, realtor, buyer_a).await;

    let repo = RealityPortalRepository::new(pool.clone());
    let leaked = repo
        .get_inquiry_for_buyer(inquiry_id, buyer_b)
        .await
        .expect("repo call failed");

    assert!(
        leaked.is_none(),
        "buyer B MUST NOT be able to read buyer A's inquiry by id (IDOR)"
    );
}

//! Pending PKCE SSO login-session store bounds (TTL sweep + capacity cap).
//!
//! `sso_login` stores server-side PKCE state (one [`PendingSsoSession`] per
//! login attempt) in an in-memory map keyed by a random session id; the
//! matching `sso_callback` redeems it by id. Abandoned attempts — a closed tab
//! or a `/login` flood — would otherwise accumulate forever, so the mint path
//! bounds the map two ways: a TTL sweep ([`prune_expired_sso_sessions`]) drops
//! sessions older than the redemption window, and a hard capacity cap
//! ([`enforce_pending_sso_session_capacity`]) evicts the oldest entries so the
//! map can never exceed [`MAX_PENDING_SSO_SESSIONS`] regardless of request
//! rate.
//!
//! Split out of `sso/mod.rs` for navigability; the items below are re-exported
//! from the parent module so call sites and tests still reach them as
//! `routes::sso::{prune_expired_sso_sessions, enforce_pending_sso_session_capacity,
//! PENDING_SSO_SESSION_TTL_MINUTES, MAX_PENDING_SSO_SESSIONS}`. Behaviour is
//! unchanged — items moved verbatim.

use super::PendingSsoSession;

/// Maximum lifetime of a pending PKCE SSO login session, in minutes.
///
/// `sso_login` stores server-side PKCE state under a random session id; the
/// matching `sso_callback` must arrive within this window or the session is
/// rejected as expired. Kept as a single constant so the callback's expiry
/// check and the opportunistic prune in `sso_login` (see
/// [`prune_expired_sso_sessions`]) can never drift apart.
pub(super) const PENDING_SSO_SESSION_TTL_MINUTES: i64 = 10;

/// Hard cap on the number of pending PKCE SSO login sessions held in memory.
///
/// The TTL sweep in [`prune_expired_sso_sessions`] bounds the map to sessions
/// created within the TTL window, but a burst of `/login` requests *within*
/// that window are all still "live" and so survive the sweep — the map could
/// still grow to one entry per request across a full TTL window (an attacker
/// hammering `/login` is a memory-DoS vector). This cap closes that gap: once
/// the map is full, minting a new session first evicts the oldest entries (see
/// [`enforce_pending_sso_session_capacity`]) so the map can never exceed this
/// many entries regardless of request rate. Mirrors the bounded per-IP
/// rate-limiter maps (`INQUIRY_RATE_LIMIT_MAX_IPS`) already used in this
/// server. ~50k `PendingSsoSession` entries is only a few MB, well above any
/// legitimate concurrent-login volume.
pub(super) const MAX_PENDING_SSO_SESSIONS: usize = 50_000;

/// Hard cap on pending PKCE SSO login sessions held in memory for a *single*
/// client IP bucket (see `client_ip_bucket`).
///
/// The global cap ([`MAX_PENDING_SSO_SESSIONS`]) bounds total memory, but it
/// evicts the globally-oldest entries regardless of *who* created them — so a
/// single source hammering the unauthenticated `/login` endpoint (which has no
/// rate limiter in front of it) can fill the map and push *other users'*
/// legitimate in-flight pending sessions past the global eviction frontier.
/// A pending session lives in the map from `sso_login` until its `sso_callback`
/// redeems it (the OAuth round-trip), so an evicted legitimate session makes the
/// victim's callback fail with `invalid_state` — a login-availability DoS that
/// the global cap alone does not stop.
///
/// This per-IP cap closes that gap: [`enforce_pending_sso_session_per_ip_cap`]
/// evicts only the *flooding* bucket's own oldest sessions, so one noisy source
/// can occupy at most this many of the map's slots and can never evict another
/// bucket's session. Mirrors the spoof-resistant per-IP keying already used by
/// the anonymous-inquiry throttle (`client_ip_bucket` / `inquiry_rate_limiters`).
///
/// Chosen generously (100 ≫ any legitimate per-user concurrent-login count, yet
/// 500× below the global cap so one bucket holds <0.2% of the map). As with the
/// inquiry throttle, clients that cannot be attributed to a real address collapse
/// into one shared `"unknown"` bucket and share this quota; a correctly
/// configured `INQUIRY_TRUSTED_PROXY_HOPS` keeps legitimate clients in their own
/// buckets.
pub(super) const MAX_PENDING_SSO_SESSIONS_PER_IP: usize = 100;

/// Drop pending PKCE sessions older than [`PENDING_SSO_SESSION_TTL_MINUTES`]
/// from `sessions`, relative to `now`.
///
/// Robustness / DoS hardening: `sso_login` stores one `PendingSsoSession` per
/// login attempt, but only the attempt whose `sso_callback` actually completes
/// is ever removed (by id). Abandoned logins — a user closing the tab, or an
/// attacker hammering `/login` — would otherwise accumulate in the in-memory
/// map forever. Such entries can never be redeemed anyway: `sso_callback`
/// already rejects any session past the same TTL. Pruning them when a new login
/// is stored therefore bounds the map to sessions created within the TTL window
/// without affecting any legitimate flow. Mirrors the accepted sweep-on-mint
/// hardening already applied to the mobile SSO token store (issue #820 / PR
/// #921).
pub(super) fn prune_expired_sso_sessions(
    sessions: &mut std::collections::HashMap<String, PendingSsoSession>,
    now: chrono::DateTime<chrono::Utc>,
) {
    let ttl = chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES);
    sessions.retain(|_, s| now - s.created_at <= ttl);
}

/// Evict the oldest pending sessions so the map holds at most `max` entries —
/// a capacity cap complementing the TTL sweep in
/// [`prune_expired_sso_sessions`].
///
/// Robustness / DoS hardening: the TTL sweep only removes sessions older than
/// [`PENDING_SSO_SESSION_TTL_MINUTES`]. A burst of `/login` requests *within*
/// that window produces entries that are all still live, so the sweep evicts
/// none of them and the map could still grow one entry per request. This cap
/// bounds the map regardless of request rate.
///
/// Called on the mint path (`sso_login`) *after* the sweep and *before* the
/// insert, so it reduces the map to at most `max - 1` entries, leaving room for
/// the caller's about-to-be-inserted session without the post-insert size
/// exceeding `max`. Eviction is oldest-first (by `created_at`): the oldest
/// pending sessions are the closest to TTL expiry and the least likely to still
/// complete their callback, so dropping them is the least disruptive choice. A
/// `max` of 0 clears the map (defensive — no pending session may be held).
///
/// Performance (issue #3738): this runs under the `sso_sessions` mutex on the
/// mint path — i.e. during the exact `/login` flood the cap defends against —
/// so it must stay cheap. Two properties keep it so:
///
/// * **No full sort, no all-keys clone.** The age threshold is selected with an
///   O(n) [`select_nth_unstable`] over a vector of `created_at` stamps (which
///   are `Copy`, so *no* session-id key strings are cloned), followed by a
///   single [`HashMap::retain`]. The previous implementation cloned *every*
///   session-id key into a `Vec` and ran an O(n·log n) sort on each
///   over-capacity mint.
/// * **Hysteresis batch trim.** Rather than evicting a single entry per mint
///   once at the cap — which re-runs the O(n) scan on *every* subsequent mint
///   while the map sits full during a flood — it trims a batch down to a
///   low-water mark (`max - max/8`). The scan then runs only once per ~`max/8`
///   inserts; the cheap inserts in between hit the early `len <= target`
///   return, so the amortized per-mint cost is O(1).
///
/// [`select_nth_unstable`]: slice::select_nth_unstable
pub(super) fn enforce_pending_sso_session_capacity(
    sessions: &mut std::collections::HashMap<String, PendingSsoSession>,
    max: usize,
) {
    if max == 0 {
        sessions.clear();
        return;
    }
    // Post-call size must stay at most `max - 1` so the caller's next insert
    // lands at <= max. This is the high-water mark that triggers a trim.
    let target = max - 1;
    if sessions.len() <= target {
        return;
    }

    // Over the high-water mark: trim a batch down to a low-water mark so this
    // O(n) scan amortizes across the next ~`batch` cheap inserts instead of
    // re-running on every mint while the map sits at capacity. `batch` is at
    // least 1, so for a tiny `max` this degrades to the exact "evict down to
    // max - 1" behaviour.
    let batch = (max / 8).max(1);
    let low_water = target.saturating_sub(batch - 1);
    let evict = sessions.len() - low_water;

    // Select the age threshold without cloning any key: collect only the
    // `created_at` stamps (`Copy`) and partition them so the `evict` oldest
    // occupy the low end. `select_nth_unstable` is O(n) average; `evict >= 1`
    // here because `sessions.len() > target >= low_water`.
    let mut ages: Vec<chrono::DateTime<chrono::Utc>> =
        sessions.values().map(|s| s.created_at).collect();
    ages.select_nth_unstable(evict - 1);
    let threshold = ages[evict - 1];

    // Drop every session at or older than the threshold. With distinct stamps
    // this removes exactly `evict`; ties at the threshold may remove a few
    // more, which is harmless — they are the oldest, nearest TTL expiry — and
    // still satisfies the `<= target` invariant (never fewer than `evict`).
    sessions.retain(|_, s| s.created_at > threshold);
}

/// Evict the oldest pending sessions *belonging to `ip_bucket`* so that bucket
/// holds at most `max_per_ip - 1` entries — a per-IP cap complementing the
/// global [`enforce_pending_sso_session_capacity`] and the TTL sweep.
///
/// Robustness / DoS hardening (per-IP fairness): the global cap bounds total
/// memory but evicts the globally-oldest sessions regardless of origin, so a
/// flood against the unauthenticated, un-rate-limited `/login` endpoint can push
/// *other* users' legitimate in-flight sessions past the global eviction frontier
/// and break their callbacks. This cap bounds any single [`client_ip_bucket`]'s
/// footprint, so a flooding source can only ever evict *its own* oldest pending
/// sessions — never a different bucket's.
///
/// Called on the mint path (`sso_login`) *before* the insert, so it reduces the
/// caller's bucket to at most `max_per_ip - 1`, leaving room for the
/// about-to-be-inserted session without the post-insert per-bucket count
/// exceeding `max_per_ip`. Eviction is oldest-first within the bucket (same
/// rationale as the global cap: the oldest are nearest TTL expiry and least
/// likely to still redeem). A `max_per_ip` of 0 drops every session for the
/// bucket (defensive).
///
/// Performance: like the global cap this uses an O(n) [`select_nth_unstable`]
/// over only the matching bucket's `created_at` stamps (`Copy`, no key clone)
/// plus a single [`std::collections::HashMap::retain`]. The mint path already
/// does an unconditional O(n) TTL sweep per call, so this adds no new asymptotic
/// cost, and it collects stamps for one bucket only (bounded by `max_per_ip`
/// once the cap holds), not the whole map.
///
/// [`client_ip_bucket`]: crate::routes::inquiries::client_ip_bucket
/// [`select_nth_unstable`]: slice::select_nth_unstable
pub(super) fn enforce_pending_sso_session_per_ip_cap(
    sessions: &mut std::collections::HashMap<String, PendingSsoSession>,
    ip_bucket: uuid::Uuid,
    max_per_ip: usize,
) {
    if max_per_ip == 0 {
        // Defensive: hold no pending session for this bucket. Other buckets
        // are untouched.
        sessions.retain(|_, s| s.ip_bucket != ip_bucket);
        return;
    }
    // Post-call per-bucket size must stay at most `max_per_ip - 1` so the
    // caller's next insert for this bucket lands at <= max_per_ip.
    let target = max_per_ip - 1;

    // Collect only this bucket's `created_at` stamps (`Copy`, no key clone).
    let mut ages: Vec<chrono::DateTime<chrono::Utc>> = sessions
        .values()
        .filter(|s| s.ip_bucket == ip_bucket)
        .map(|s| s.created_at)
        .collect();
    if ages.len() <= target {
        return;
    }

    // Partition so the `evict` oldest occupy the low end; `evict >= 1` because
    // `ages.len() > target`. O(n) average, no full sort.
    let evict = ages.len() - target;
    ages.select_nth_unstable(evict - 1);
    let threshold = ages[evict - 1];

    // Drop this bucket's sessions at or older than the threshold; every entry
    // in a *different* bucket is retained unconditionally, so a flooding source
    // can only ever evict its own sessions. Ties at the threshold may remove a
    // few extra of this bucket's oldest — harmless and still leaves `<= target`.
    sessions.retain(|_, s| s.ip_bucket != ip_bucket || s.created_at > threshold);
}

#[cfg(test)]
mod tests {
    //! Unit tests for the pending-session store bounds defined in this
    //! module (TTL prune, global capacity cap, per-IP cap). Kept beside the
    //! code they cover so a change to the bounds logic no longer churns the
    //! shared `sso/tests.rs` monolith (moved verbatim out of it).
    // ============ Pending-session prune tests ============

    #[cfg(test)]
    mod pending_session_prune_tests {
        use super::super::{
            prune_expired_sso_sessions, PendingSsoSession, PENDING_SSO_SESSION_TTL_MINUTES,
        };
        use std::collections::HashMap;

        fn session(created_at: chrono::DateTime<chrono::Utc>) -> PendingSsoSession {
            PendingSsoSession {
                code_verifier: "verifier".to_string(),
                redirect_uri: None,
                created_at,
                ip_bucket: uuid::Uuid::nil(),
            }
        }

        /// Abandoned sessions older than the TTL are dropped while still-live ones
        /// are kept — the core bound on unbounded in-memory growth.
        #[test]
        fn prunes_expired_keeps_live() {
            let now = chrono::Utc::now();
            let mut sessions = HashMap::new();
            sessions.insert(
                "fresh".to_string(),
                session(now - chrono::Duration::minutes(1)),
            );
            sessions.insert(
                "stale".to_string(),
                session(now - chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES + 5)),
            );

            prune_expired_sso_sessions(&mut sessions, now);

            assert!(sessions.contains_key("fresh"), "live session must survive");
            assert!(
                !sessions.contains_key("stale"),
                "abandoned session past the TTL must be pruned"
            );
        }

        /// A session exactly at the TTL boundary is retained (`<=`), matching the
        /// callback's own `> TTL` expiry check so a session is never pruned while
        /// the callback would still accept it; one second past is pruned.
        #[test]
        fn boundary_is_inclusive() {
            let now = chrono::Utc::now();
            let mut sessions = HashMap::new();
            sessions.insert(
                "at_ttl".to_string(),
                session(now - chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES)),
            );
            sessions.insert(
                "just_past".to_string(),
                session(
                    now - chrono::Duration::minutes(PENDING_SSO_SESSION_TTL_MINUTES)
                        - chrono::Duration::seconds(1),
                ),
            );

            prune_expired_sso_sessions(&mut sessions, now);

            assert!(
                sessions.contains_key("at_ttl"),
                "a session exactly at the TTL must still be redeemable"
            );
            assert!(
                !sessions.contains_key("just_past"),
                "a session one second past the TTL must be pruned"
            );
        }

        /// Pruning an empty map is a no-op (no panic, stays empty).
        #[test]
        fn empty_map_is_noop() {
            let mut sessions: HashMap<String, PendingSsoSession> = HashMap::new();
            prune_expired_sso_sessions(&mut sessions, chrono::Utc::now());
            assert!(sessions.is_empty());
        }
    }

    // ============ Pending-session capacity-cap tests ============

    #[cfg(test)]
    mod pending_session_capacity_tests {
        use super::super::{enforce_pending_sso_session_capacity, PendingSsoSession};
        use std::collections::HashMap;

        /// Build a session created `age_secs` seconds before `base` so tests can
        /// order entries by age deterministically.
        fn session_at(base: chrono::DateTime<chrono::Utc>, age_secs: i64) -> PendingSsoSession {
            PendingSsoSession {
                code_verifier: "verifier".to_string(),
                redirect_uri: None,
                created_at: base - chrono::Duration::seconds(age_secs),
                ip_bucket: uuid::Uuid::nil(),
            }
        }

        /// Below the cap, the capacity enforcement is a no-op — every live session
        /// is kept (the TTL sweep is the only thing that removes entries here).
        #[test]
        fn under_capacity_keeps_all() {
            let now = chrono::Utc::now();
            let mut sessions = HashMap::new();
            for i in 0..2 {
                sessions.insert(format!("s{i}"), session_at(now, i));
            }

            enforce_pending_sso_session_capacity(&mut sessions, 5);

            assert_eq!(sessions.len(), 2, "below the cap nothing is evicted");
        }

        /// The core bound: a flood of *still-live* sessions (none TTL-expired) must
        /// not grow the map past the cap. When the map is at the cap, enforcing it
        /// leaves room for one more insert (reduces to `max - 1`) by evicting the
        /// OLDEST entries, so the post-insert size can never exceed `max`.
        #[test]
        fn at_capacity_evicts_oldest_to_make_room() {
            let now = chrono::Utc::now();
            let mut sessions = HashMap::new();
            // 5 live sessions, distinct ages: s0 newest … s4 oldest.
            for i in 0..5 {
                sessions.insert(format!("s{i}"), session_at(now, i));
            }

            enforce_pending_sso_session_capacity(&mut sessions, 5);

            // Reduced to max - 1 = 4 so the caller's next insert lands at <= max.
            assert_eq!(sessions.len(), 4, "at the cap, make room for one insert");
            // The single oldest (s4) must be the one evicted; the 4 newest survive.
            assert!(
                !sessions.contains_key("s4"),
                "oldest session is evicted first"
            );
            for i in 0..4 {
                assert!(
                    sessions.contains_key(&format!("s{i}")),
                    "newer session s{i} must survive capacity eviction"
                );
            }
        }

        /// Over the cap (e.g. a cap lowered at runtime, or many inserts raced the
        /// lock) the oldest entries are evicted until `max - 1` remain.
        #[test]
        fn over_capacity_trims_to_room_for_one() {
            let now = chrono::Utc::now();
            let mut sessions = HashMap::new();
            for i in 0..10 {
                sessions.insert(format!("s{i}"), session_at(now, i));
            }

            enforce_pending_sso_session_capacity(&mut sessions, 4);

            assert_eq!(sessions.len(), 3, "trimmed to max - 1");
            // The 3 newest (smallest age) survive: s0, s1, s2.
            for i in 0..3 {
                assert!(sessions.contains_key(&format!("s{i}")));
            }
            for i in 3..10 {
                assert!(!sessions.contains_key(&format!("s{i}")));
            }
        }

        /// Regression (issue #3738): at a realistic cap, hitting capacity must trim
        /// a *batch* down to a low-water mark (`max - max/8`), not a single entry.
        ///
        /// The old implementation evicted down to exactly `max - 1`, so once the map
        /// sat at the cap *every* subsequent mint re-ran a full O(n·log n) sort +
        /// all-keys clone under the lock — the pathological case during a `/login`
        /// flood. Trimming a batch means the expensive scan runs only once per
        /// ~`max/8` inserts (the cheap `len <= target` early-return handles the rest),
        /// giving amortized O(1) per mint. This test pins the batch (>1) eviction so
        /// the per-mint regression can't silently return.
        #[test]
        fn at_capacity_trims_a_batch_for_amortization() {
            let now = chrono::Utc::now();
            let max = 64usize;
            let mut sessions = HashMap::new();
            // Fill exactly to the cap with distinct ages: s0 newest … s63 oldest.
            for i in 0..max {
                sessions.insert(format!("s{i}"), session_at(now, i as i64));
            }

            enforce_pending_sso_session_capacity(&mut sessions, max);

            // batch = max/8 = 8 → low_water = (max - 1) - (batch - 1) = max - batch.
            let batch = max / 8;
            let low_water = max - batch;
            assert_eq!(
                sessions.len(),
                low_water,
                "hitting the cap trims a batch down to the low-water mark, not one entry"
            );
            assert!(
                batch > 1,
                "the batch must be >1 so a later mint can insert without re-scanning"
            );
            // The `batch` oldest (largest age) are the ones evicted; the rest survive.
            for i in 0..low_water {
                assert!(
                    sessions.contains_key(&format!("s{i}")),
                    "newer session s{i} must survive the batch trim"
                );
            }
            for i in low_water..max {
                assert!(
                    !sessions.contains_key(&format!("s{i}")),
                    "oldest session s{i} must be evicted in the batch"
                );
            }
        }

        /// A zero cap clears the map (defensive — no entry may be held).
        #[test]
        fn zero_cap_clears() {
            let now = chrono::Utc::now();
            let mut sessions = HashMap::new();
            sessions.insert("s0".to_string(), session_at(now, 0));
            enforce_pending_sso_session_capacity(&mut sessions, 0);
            assert!(sessions.is_empty());
        }

        /// Ties at the eviction threshold must never leave the map *above* the
        /// `max - 1` high-water mark — the DoS bound the cap exists to hold.
        ///
        /// The threshold is picked by value (`created_at`), then everything at or
        /// older than it is dropped with a single `retain(created_at > threshold)`.
        /// When several of the oldest sessions share one `created_at` stamp (a burst
        /// minted inside the same clock tick), that stamp can land exactly on the
        /// threshold, so the `retain` drops the whole tied cluster — a few *more*
        /// than the bare `evict` count. The docstring promises this is harmless:
        /// post-call size stays `<= target` (never exceeds the cap) and no entry
        /// *newer* than the threshold is ever collateral. This pins both halves so a
        /// future tweak to the select/retain logic (e.g. `>` → `>=`, or a different
        /// nth index) can't silently break the bound.
        #[test]
        fn ties_at_threshold_hold_target_invariant() {
            let now = chrono::Utc::now();
            let max = 5usize; // batch degrades to 1 → low-water == target == 4.
            let target = max - 1;
            let mut sessions = HashMap::new();
            // Three distinct newest entries …
            for i in 0..3 {
                sessions.insert(format!("new{i}"), session_at(now, i));
            }
            // … plus three sharing one *older* stamp straddling the threshold.
            for i in 0..3 {
                sessions.insert(format!("tied{i}"), session_at(now, 100));
            }
            let before = sessions.len(); // 6

            enforce_pending_sso_session_capacity(&mut sessions, max);

            // The DoS bound: never left above `max - 1`, so the caller's next
            // insert still lands at `<= max`.
            assert!(
                sessions.len() <= target,
                "tie over-eviction must never leave the map above the cap"
            );
            // The documented floor: at least `evict` were removed (ties only ever
            // remove *more*, never fewer).
            let evict = before - target;
            assert!(
                before - sessions.len() >= evict,
                "ties must never cause fewer than `evict` removals"
            );
            // Every entry newer than the tied cluster survives; the whole tied
            // (oldest) cluster is evicted.
            for i in 0..3 {
                assert!(
                    sessions.contains_key(&format!("new{i}")),
                    "a session newer than the threshold must never be collateral"
                );
                assert!(
                    !sessions.contains_key(&format!("tied{i}")),
                    "the tied oldest cluster at the threshold is evicted"
                );
            }
        }
    }

    // ============ Pending-session per-IP cap tests ============

    #[cfg(test)]
    mod pending_session_per_ip_tests {
        use super::super::{enforce_pending_sso_session_per_ip_cap, PendingSsoSession};
        use std::collections::HashMap;
        use uuid::Uuid;

        /// A pending session for `ip_bucket`, created `age_secs` before `base` so
        /// tests can order a bucket's entries by age deterministically.
        fn session_for(
            base: chrono::DateTime<chrono::Utc>,
            age_secs: i64,
            ip_bucket: Uuid,
        ) -> PendingSsoSession {
            PendingSsoSession {
                code_verifier: "verifier".to_string(),
                redirect_uri: None,
                created_at: base - chrono::Duration::seconds(age_secs),
                ip_bucket,
            }
        }

        /// Below the per-IP cap nothing is evicted — the enforcement is a no-op.
        #[test]
        fn under_cap_keeps_all() {
            let now = chrono::Utc::now();
            let attacker = Uuid::from_u128(1);
            let mut sessions = HashMap::new();
            for i in 0..2 {
                sessions.insert(format!("a{i}"), session_for(now, i, attacker));
            }

            enforce_pending_sso_session_per_ip_cap(&mut sessions, attacker, 5);

            assert_eq!(sessions.len(), 2, "below the per-IP cap nothing is evicted");
        }

        /// The core guard: a single source flooding `/login` is bounded to its own
        /// `max_per_ip - 1` slots, and the eviction removes ONLY that bucket's
        /// oldest sessions — never a different client's legitimate in-flight session.
        ///
        /// Regression for the login-availability DoS: the global cap evicts the
        /// globally-oldest entry regardless of origin, so without a per-IP cap an
        /// attacker's flood could evict a victim's pending session and break its
        /// callback. Here the victim's (older) session MUST survive while the
        /// attacker's bucket is trimmed.
        #[test]
        fn floods_own_bucket_without_evicting_other_clients() {
            let now = chrono::Utc::now();
            let attacker = Uuid::from_u128(0xA);
            let victim = Uuid::from_u128(0xB);
            let mut sessions = HashMap::new();

            // The victim's legitimate session is OLDER than the attacker's flood,
            // so a naive global oldest-first eviction would drop it first.
            sessions.insert("victim".to_string(), session_for(now, 120, victim));
            // Attacker hammers /login: 6 live sessions in one bucket, newer than the
            // victim's. a0 newest … a5 oldest (but all newer than `victim`).
            for i in 0..6 {
                sessions.insert(format!("a{i}"), session_for(now, i, attacker));
            }

            // Cap the attacker's bucket at 4 (room for the 7th insert).
            enforce_pending_sso_session_per_ip_cap(&mut sessions, attacker, 4);

            // The victim's session — a different bucket — is untouched.
            assert!(
                sessions.contains_key("victim"),
                "a flood in another bucket must never evict the victim's session"
            );
            // The attacker's bucket is trimmed to max_per_ip - 1 = 3.
            let attacker_remaining = sessions
                .values()
                .filter(|s| s.ip_bucket == attacker)
                .count();
            assert_eq!(
                attacker_remaining, 3,
                "the flooding bucket is capped to max_per_ip - 1"
            );
            // ...and it is the attacker's OLDEST that were evicted (a0..a2 survive).
            for i in 0..3 {
                assert!(
                    sessions.contains_key(&format!("a{i}")),
                    "the flooding bucket's newest entries survive"
                );
            }
            for i in 3..6 {
                assert!(
                    !sessions.contains_key(&format!("a{i}")),
                    "the flooding bucket's oldest entries are evicted"
                );
            }
        }

        /// Only the targeted bucket is scanned/evicted even when several buckets sit
        /// over the cap: enforcing for one bucket leaves the others at their current
        /// size.
        #[test]
        fn evicts_only_the_targeted_bucket() {
            let now = chrono::Utc::now();
            let bucket_a = Uuid::from_u128(0xA);
            let bucket_b = Uuid::from_u128(0xB);
            let mut sessions = HashMap::new();
            for i in 0..5 {
                sessions.insert(format!("a{i}"), session_for(now, i, bucket_a));
                sessions.insert(format!("b{i}"), session_for(now, i, bucket_b));
            }

            enforce_pending_sso_session_per_ip_cap(&mut sessions, bucket_a, 3);

            assert_eq!(
                sessions
                    .values()
                    .filter(|s| s.ip_bucket == bucket_a)
                    .count(),
                2,
                "targeted bucket trimmed to max_per_ip - 1"
            );
            assert_eq!(
                sessions
                    .values()
                    .filter(|s| s.ip_bucket == bucket_b)
                    .count(),
                5,
                "an untargeted bucket is left entirely alone"
            );
        }

        /// Ties at the eviction threshold *within a bucket* must never leave that
        /// bucket above its `max_per_ip - 1` cap, and must never touch another
        /// bucket — the per-IP fairness guarantee under a same-tick flood.
        ///
        /// Mirrors the global cap's tie test: when the flooding bucket's oldest
        /// sessions share one `created_at` stamp that lands on the threshold, the
        /// `retain` drops the whole tied cluster (a few more than `evict`). That is
        /// harmless — the bucket stays `<= target`, only the bucket's own newest
        /// survive, and a different client's session is never collateral.
        #[test]
        fn ties_at_threshold_within_bucket_hold_cap() {
            let now = chrono::Utc::now();
            let attacker = Uuid::from_u128(0xA);
            let victim = Uuid::from_u128(0xB);
            let max_per_ip = 4usize;
            let target = max_per_ip - 1;
            let mut sessions = HashMap::new();

            // A different client's session — must be untouched regardless of ties.
            sessions.insert("victim".to_string(), session_for(now, 50, victim));
            // Attacker bucket: three distinct newest …
            for i in 0..3 {
                sessions.insert(format!("a{i}"), session_for(now, i, attacker));
            }
            // … plus three sharing one older stamp straddling the threshold.
            for i in 0..3 {
                sessions.insert(format!("tied{i}"), session_for(now, 100, attacker));
            }

            enforce_pending_sso_session_per_ip_cap(&mut sessions, attacker, max_per_ip);

            let attacker_remaining = sessions
                .values()
                .filter(|s| s.ip_bucket == attacker)
                .count();
            assert!(
                attacker_remaining <= target,
                "tie over-eviction must never leave the bucket above its cap"
            );
            // The attacker's newest survive; the tied oldest cluster is evicted.
            for i in 0..3 {
                assert!(
                    sessions.contains_key(&format!("a{i}")),
                    "the bucket's entries newer than the threshold survive"
                );
                assert!(
                    !sessions.contains_key(&format!("tied{i}")),
                    "the bucket's tied oldest cluster at the threshold is evicted"
                );
            }
            // Fairness: a different bucket is never collateral of a tie.
            assert!(
                sessions.contains_key("victim"),
                "a tie in the flooding bucket must never evict another client"
            );
        }

        /// A zero per-IP cap drops every session for that bucket (defensive) while
        /// leaving other buckets intact.
        #[test]
        fn zero_cap_clears_only_that_bucket() {
            let now = chrono::Utc::now();
            let bucket_a = Uuid::from_u128(0xA);
            let bucket_b = Uuid::from_u128(0xB);
            let mut sessions = HashMap::new();
            sessions.insert("a0".to_string(), session_for(now, 0, bucket_a));
            sessions.insert("b0".to_string(), session_for(now, 0, bucket_b));

            enforce_pending_sso_session_per_ip_cap(&mut sessions, bucket_a, 0);

            assert!(!sessions.contains_key("a0"), "zero cap clears the bucket");
            assert!(sessions.contains_key("b0"), "other buckets are untouched");
        }
    }
}

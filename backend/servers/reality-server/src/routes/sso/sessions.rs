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

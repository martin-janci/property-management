//! Regression: reality-server alert workers must be spawned under panic
//! supervision, not fire-and-forget.
//!
//! The three alert workers (`SavedSearchAlertWorker`, `SearchAlertDrainerWorker`,
//! `FavoriteAlertWorker`) run detached poll loops whose `JoinHandle` `main.rs`
//! deliberately drops. Previously each used a bare `tokio::spawn(loop { … })`:
//! a panic inside a poll iteration unwound the task and *silently* killed the
//! worker for the rest of the process — the `JoinError` landed in the dropped
//! handle, so there was no log, no metric and no restart.
//!
//! All three now route their spawn through
//! [`reality_server::services::spawn_alert_worker`], a thin adapter over
//! `common::tasks::spawn_supervised`. This test exercises that shared adapter
//! with no database: a poll loop that panics on its first attempt must be
//! caught and restarted, not swallowed.
//!
//! On `dev` (before the fix) `spawn_alert_worker` does not exist, so this test
//! file does not compile — i.e. it fails without the fix (IG3).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reality_server::services::spawn_alert_worker;

/// A supervised worker whose loop panics on the first attempt must have that
/// panic caught + the loop restarted, rather than the panic escaping as an
/// unobserved `JoinError` (the old fire-and-forget behaviour).
#[tokio::test]
async fn alert_worker_panic_is_supervised_not_swallowed() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&attempts);

    let handle = spawn_alert_worker("test.alert_worker_supervision", move || {
        let attempts = Arc::clone(&attempts);
        async move {
            let attempt = attempts.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                // Simulate a panic inside a poll iteration (e.g. an `unwrap`
                // on an unexpected `None`). Under the old bare `tokio::spawn`
                // this panic would be silently lost in the dropped handle.
                panic!("simulated alert-worker poll panic");
            }
            // Second attempt: return cleanly so the supervisor stops, giving
            // the test a deterministic completion point.
        }
    });

    // The supervisor's handle resolves only once the worker returns normally —
    // which only happens on the *second* attempt. Reaching here proves the
    // first-attempt panic was caught and the loop was restarted. The default
    // supervisor backoff is ~1s, so 10s is a comfortable ceiling.
    let joined = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("supervisor did not finish within 10s");

    // The supervisor task itself must never panic: it absorbs the worker panic.
    joined.expect("supervisor task must not panic — it catches the worker panic");

    assert_eq!(
        seen.load(Ordering::SeqCst),
        2,
        "worker should run twice: the initial panic plus exactly one restart"
    );
}

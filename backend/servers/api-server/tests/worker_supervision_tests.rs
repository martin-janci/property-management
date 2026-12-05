//! Regression (#3996 follow-up): the api-server report and automation workers
//! must be spawned under panic supervision, not fire-and-forget.
//!
//! PR #3794 added two detached background workers — [`ReportWorker`] (scheduled
//! report executions + large exports) and [`AutomationWorker`] (schedule /
//! condition / delayed-continuation passes). Both used a bare
//! `tokio::spawn(async move { loop { ticker.tick().await; … } })` whose
//! `JoinHandle` `main.rs` binds to `_report_worker_handle` /
//! `_automation_worker_handle` and then drops. A panic inside a tick (an
//! `unwrap`, an arithmetic overflow in a formatter, a panic in a dependency)
//! unwound the task and *silently* killed the worker for the rest of the
//! process — the `JoinError` landed in the dropped handle, so there was no log,
//! no metric and no restart.
//!
//! Both workers now route their spawn through
//! [`api_server::services::spawn_background_worker`], a thin adapter over
//! `common::tasks::spawn_supervised` (mirroring `reality-server`'s
//! `spawn_alert_worker` from #3995). This test exercises that shared adapter
//! with no database: a poll loop that panics on its first attempt must be
//! caught and restarted, not swallowed.
//!
//! On `dev` (before the fix) `spawn_background_worker` does not exist, so this
//! test file does not compile — i.e. it fails without the fix (IG3).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use api_server::services::spawn_background_worker;

/// A supervised worker whose loop panics on the first attempt must have that
/// panic caught + the loop restarted, rather than the panic escaping as an
/// unobserved `JoinError` (the old fire-and-forget behaviour of
/// `ReportWorker::start` / `AutomationWorker::start`).
#[tokio::test]
async fn background_worker_panic_is_supervised_not_swallowed() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&attempts);

    let handle = spawn_background_worker("test.worker_supervision", move || {
        let attempts = Arc::clone(&attempts);
        async move {
            let attempt = attempts.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                // Simulate a panic inside a poll tick (e.g. an `unwrap` on an
                // unexpected `None`). Under the old bare `tokio::spawn` this
                // panic would be silently lost in the dropped handle.
                panic!("simulated background-worker tick panic");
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

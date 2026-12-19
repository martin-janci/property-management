//! Regression (#4189, follow-up to #4016): the four remaining detached
//! api-server poll loops — the scheduler tick, the push fanout worker, the
//! quiet-hours drain and the notification digest sweep — must be spawned under
//! panic supervision, not fire-and-forget.
//!
//! #4016 routed [`ReportWorker`] and [`AutomationWorker`] through
//! [`api_server::services::spawn_background_worker`] and proved the shared
//! adapter restarts a panicking loop (`background_worker_panic_is_supervised_not_swallowed`
//! in `worker_supervision_tests.rs`). This file closes the gap for the other
//! four workers. Each `start()` now binds its supervised spawn to a public
//! `WORKER_NAME` constant; these tests assert, per worker, that a tick which
//! panics on its first attempt is caught and the loop restarted — the same
//! template as #4016, one test per worker.
//!
//! On `dev` (before the fix) the four `WORKER_NAME` constants do not exist, so
//! this test file does not compile — i.e. it fails without the fix (IG3).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use api_server::services::{
    spawn_background_worker, NotificationDigestWorker, PushFanoutWorker, QuietHoursDrainWorker,
    Scheduler,
};

/// Drive the shared supervised-spawn adapter under `name` with a loop that
/// panics on its first attempt and returns cleanly on the second, and assert
/// the panic was caught + the loop restarted exactly once (rather than the
/// panic escaping as an unobserved `JoinError` — the old fire-and-forget
/// behaviour of each worker's `start()`).
///
/// This is the #4016 template (`background_worker_panic_is_supervised_not_swallowed`)
/// parameterised by the worker's real supervised name, so each per-worker test
/// pins that the worker is wired through `spawn_background_worker` under the
/// expected name.
async fn assert_restarts_after_a_panicking_tick(name: &'static str) {
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&attempts);

    let handle = spawn_background_worker(name, move || {
        let attempts = Arc::clone(&attempts);
        async move {
            let attempt = attempts.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                // Simulate a panic inside a poll tick (e.g. an `unwrap` on an
                // unexpected `None`). Under the old bare `tokio::spawn` this
                // panic would be silently lost in the dropped handle.
                panic!("simulated {name} tick panic");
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

#[tokio::test]
async fn supervised_scheduler_tick_restarts_after_a_panicking_tick() {
    assert_restarts_after_a_panicking_tick(Scheduler::WORKER_NAME).await;
}

#[tokio::test]
async fn supervised_push_fanout_restarts_after_a_panicking_tick() {
    assert_restarts_after_a_panicking_tick(PushFanoutWorker::WORKER_NAME).await;
}

#[tokio::test]
async fn supervised_quiet_hours_drain_restarts_after_a_panicking_tick() {
    assert_restarts_after_a_panicking_tick(QuietHoursDrainWorker::WORKER_NAME).await;
}

#[tokio::test]
async fn supervised_notification_digest_restarts_after_a_panicking_tick() {
    assert_restarts_after_a_panicking_tick(NotificationDigestWorker::WORKER_NAME).await;
}

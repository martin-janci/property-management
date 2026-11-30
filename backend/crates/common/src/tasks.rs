//! Supervision for long-running background worker loops.
//!
//! # Why this exists
//!
//! The backend spawns a number of detached background workers — the scheduler
//! tick loop, the push-fanout drainer, notification digest/quiet-hours drains,
//! syndication, the reality search-alert drainers, etc. The canonical shape is:
//!
//! ```ignore
//! pub fn start(self) -> tokio::task::JoinHandle<()> {
//!     tokio::spawn(async move {
//!         let mut ticker = interval(Duration::from_secs(poll_secs));
//!         loop {
//!             ticker.tick().await;
//!             self.do_one_tick().await; // <-- a panic in here is fatal
//!         }
//!     })
//! }
//! ```
//!
//! The returned [`JoinHandle`](tokio::task::JoinHandle) is almost always
//! **dropped** (detached) by the caller. That makes the spawn *unsupervised*:
//! if the loop body ever panics, the spawned task unwinds and dies, the
//! `JoinError` is never observed by anyone, and the worker is gone for the rest
//! of the process lifetime — **silently**. No log, no restart, no metric. A
//! single malformed row or an `unwrap()` on a transient `None` can therefore
//! permanently take a whole subsystem (push delivery, scheduled jobs, alert
//! fan-out) offline until the next deploy, with nothing in the logs to say so.
//!
//! The scheduler already defends its *inner* jobs with a per-job
//! `catch_unwind` boundary, but that only protects the work done inside one
//! tick — it does not protect the loop/task itself, and nothing else reuses it.
//!
//! # What this provides
//!
//! [`spawn_supervised`] wraps a worker's run-to-completion future in a
//! supervisor task. The worker future is run as a **child task**; the
//! supervisor awaits its [`JoinHandle`](tokio::task::JoinHandle) and inspects
//! the outcome:
//!
//! * **normal completion** — the worker chose to stop (e.g. it saw a disabled
//!   flag, or a shutdown signal). Supervision ends cleanly.
//! * **panic** — the panic is caught at the child-task boundary (it can never
//!   unwind into the supervisor), logged at `error` with the worker name and
//!   the panic payload, counted via the `supervised_worker_panics_total`
//!   metric, and the worker is **restarted** after a bounded exponential
//!   backoff. The panic is therefore *surfaced*, not swallowed.
//! * **cancellation** — the supervisor task itself is being torn down; it exits.
//!
//! A worker that panics immediately in a tight loop would otherwise hot-spin;
//! [`SupervisorConfig::max_restarts`] bounds that — after the cap the supervisor
//! logs a final `error` and gives up rather than burning a core.
//!
//! This is the adoption primitive: existing `start()` methods can swap their
//! bare `tokio::spawn(loop { … })` for `spawn_supervised(name, || loop { … })`
//! (the worker state must be reconstructible per attempt — typically an `Arc`
//! clone captured by the factory closure).
//!
//! It lives in `common` (not `api-core`) so the crates that actually own the
//! long-running detached worker loops — `integrations` (the event-bus subscriber
//! dispatch loop, the Redis pub/sub forwarders) and `db` — can depend on it
//! without a dependency cycle (`api-core` depends on `integrations`/`db`, never
//! the reverse). `api-core::tasks` re-exports it for callers that reach for it
//! there.

use std::future::Future;
use std::time::Duration;
use tokio::task::JoinHandle;

/// Tuning for a supervised worker's restart policy.
#[derive(Debug, Clone, Copy)]
pub struct SupervisorConfig {
    /// Backoff before the first restart after a panic. Doubles on each
    /// consecutive restart up to [`Self::max_backoff`]. `Duration::ZERO`
    /// restarts immediately (used in tests).
    pub min_backoff: Duration,
    /// Upper bound on the restart backoff.
    pub max_backoff: Duration,
    /// Maximum number of restarts before the supervisor gives up. `None` means
    /// restart forever (the default for a production worker that should always
    /// be running). `Some(n)` caps a pathologically panicking worker so it
    /// cannot hot-loop a core indefinitely.
    pub max_restarts: Option<u32>,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            min_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(30),
            max_restarts: None,
        }
    }
}

/// Spawn a supervised background worker loop.
///
/// `make_future` is a factory that produces the worker's run-to-completion
/// future. It is called once per attempt, so the worker can be restarted after
/// a panic — capture an [`Arc`](std::sync::Arc) of the shared state in the
/// closure and clone it per call.
///
/// Returns the [`JoinHandle`] of the **supervisor** task (not the worker). The
/// supervisor outlives any single worker panic; awaiting its handle resolves
/// only when the worker completes normally or the restart cap is hit. Dropping
/// the handle is fine — unlike a bare `tokio::spawn`, a dropped supervised
/// worker still logs and restarts on panic instead of dying silently.
///
/// See the [module docs](self) for the full rationale.
pub fn spawn_supervised<F, Fut>(
    name: &'static str,
    mut make_future: F,
    config: SupervisorConfig,
) -> JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        let mut restarts: u32 = 0;
        let mut backoff = config.min_backoff;
        loop {
            // Run the worker as its own child task so a panic unwinds into a
            // `JoinError` we can observe here, rather than tearing down this
            // supervisor. This needs no `AssertUnwindSafe`: the panicking
            // future's state is confined to the child task and dropped on
            // unwind; the supervisor shares nothing mutable with it.
            let child = tokio::spawn(make_future());
            match child.await {
                Ok(()) => {
                    tracing::debug!(
                        worker = name,
                        "supervised worker returned; supervision ending"
                    );
                    return;
                }
                Err(join_err) if join_err.is_cancelled() => {
                    tracing::warn!(
                        worker = name,
                        "supervised worker task cancelled; supervision ending"
                    );
                    return;
                }
                Err(join_err) => {
                    // A panic. `is_panic()` is implied here (not cancelled).
                    restarts = restarts.saturating_add(1);
                    metrics::counter!(
                        "supervised_worker_panics_total",
                        "worker" => name
                    )
                    .increment(1);
                    let payload = join_err.into_panic();
                    tracing::error!(
                        worker = name,
                        restarts,
                        panic = %panic_message(payload.as_ref()),
                        "supervised background worker panicked; caught by supervisor \
                         — restarting (was previously swallowed silently)"
                    );
                    if let Some(max) = config.max_restarts {
                        if restarts >= max {
                            tracing::error!(
                                worker = name,
                                restarts,
                                "supervised worker exceeded max restarts; giving up \
                                 — subsystem is now stopped (needs operator attention)"
                            );
                            return;
                        }
                    }
                    if !backoff.is_zero() {
                        tokio::time::sleep(backoff).await;
                        backoff = backoff.saturating_mul(2).min(config.max_backoff);
                    }
                }
            }
        }
    })
}

/// Best-effort extraction of a panic payload's message for structured logging.
///
/// Mirrors the scheduler's existing `panic_message` helper so supervised-worker
/// panic logs read the same as the per-job ones.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = panic.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = panic.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn fast_config(max_restarts: Option<u32>) -> SupervisorConfig {
        SupervisorConfig {
            min_backoff: Duration::ZERO,
            max_backoff: Duration::ZERO,
            max_restarts,
        }
    }

    /// Characterization test for the finding: a panicking background worker is
    /// **no longer swallowed silently**.
    ///
    /// The worker panics on its first run. Under the old bare-`tokio::spawn`
    /// behavior the task would die on that panic, the `JoinError` would be
    /// dropped unobserved, and the second run would never happen — so the
    /// channel receive below would hang until the timeout and the test would
    /// fail. With supervision the panic is caught, logged, counted, and the
    /// worker is restarted, so the second run fires and signals. Receiving that
    /// signal is the proof the panic was surfaced rather than swallowed.
    #[tokio::test]
    async fn panic_is_not_swallowed_silently() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<usize>();

        let attempts_f = attempts.clone();
        let handle = spawn_supervised(
            "test_panicking_worker",
            move || {
                let attempts = attempts_f.clone();
                let tx = tx.clone();
                async move {
                    let n = attempts.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        panic!("boom from worker body");
                    }
                    // Second attempt: we only get here if the supervisor caught
                    // the first panic and restarted us.
                    let _ = tx.send(n);
                    // Return normally so supervision ends.
                }
            },
            fast_config(Some(5)),
        );

        let got = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await;
        assert_eq!(
            got.ok().flatten(),
            Some(1),
            "supervisor must catch the worker panic and restart it (panic must not be swallowed silently)"
        );
        let _ = handle.await;
    }

    /// A worker that returns normally runs exactly once — the supervisor must
    /// not treat a clean completion as something to restart.
    #[tokio::test]
    async fn clean_return_ends_supervision_without_restart() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_f = attempts.clone();
        let handle = spawn_supervised(
            "test_clean_worker",
            move || {
                let attempts = attempts_f.clone();
                async move {
                    attempts.fetch_add(1, Ordering::SeqCst);
                }
            },
            SupervisorConfig::default(),
        );
        handle.await.expect("supervisor task should join cleanly");
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            1,
            "a cleanly-returning worker must run exactly once"
        );
    }

    /// A worker that always panics must not hot-loop forever: the supervisor
    /// gives up after `max_restarts` and the supervisor task terminates.
    #[tokio::test]
    async fn gives_up_after_max_restarts() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_f = attempts.clone();
        let handle = spawn_supervised(
            "test_always_panics",
            move || {
                let attempts = attempts_f.clone();
                async move {
                    attempts.fetch_add(1, Ordering::SeqCst);
                    panic!("always boom");
                }
            },
            fast_config(Some(3)),
        );
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("supervisor must give up, not hot-loop forever")
            .expect("supervisor task should join cleanly");
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            3,
            "worker should run exactly max_restarts times then the supervisor gives up"
        );
    }

    /// Proves the exact wiring shape used by the real call sites — the
    /// `integrations` event-bus subscriber loop and the Redis pub/sub
    /// forwarders — survives a panic and **resumes processing**.
    ///
    /// Those loops consume a `tokio::sync::broadcast` receiver, so the factory
    /// closure rebuilds a fresh receiver per attempt with `resubscribe()`
    /// (exactly what the wired `spawn_supervised(..)` call sites do). Here the
    /// first attempt panics mid-loop; the supervisor must catch it and restart
    /// the factory, and the restarted loop must then receive a message
    /// published *after* the restart and forward it. Receiving the forwarded
    /// message is the proof that a wired worker restarts after a panic and keeps
    /// doing its job — the whole point of the primitive existing.
    #[tokio::test]
    async fn wired_broadcast_forwarder_restarts_after_panic_and_resumes() {
        // `src` models the upstream the worker subscribes to; `out` is where the
        // worker forwards. This mirrors event_bus/redis: subscribe -> loop ->
        // forward.
        let (src_tx, src_rx) = tokio::sync::broadcast::channel::<u32>(16);
        let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<u32>();
        let attempts = Arc::new(AtomicUsize::new(0));

        let attempts_f = attempts.clone();
        let handle = spawn_supervised(
            "test_wired_broadcast_forwarder",
            move || {
                // Per-attempt reconstruction, identical to the real call sites.
                let mut rx = src_rx.resubscribe();
                let out_tx = out_tx.clone();
                let attempts = attempts_f.clone();
                async move {
                    // First attempt panics mid-loop; a bare `tokio::spawn` would
                    // make the subscription vanish here forever.
                    if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                        panic!("boom inside the subscriber loop");
                    }
                    while let Ok(msg) = rx.recv().await {
                        let _ = out_tx.send(msg);
                    }
                }
            },
            fast_config(Some(5)),
        );

        // Wait for the restart (attempt 2) before publishing, since `resubscribe`
        // only sees messages sent after the receiver is live.
        while attempts.load(Ordering::SeqCst) < 2 {
            tokio::task::yield_now().await;
        }
        src_tx.send(42).expect("broadcast send");

        let got = tokio::time::timeout(Duration::from_secs(5), out_rx.recv()).await;
        assert_eq!(
            got.ok().flatten(),
            Some(42),
            "the wired, resubscribing forwarder must restart after its loop panics \
             and resume forwarding (panic must not silently kill the subscription)"
        );

        drop(src_tx); // closes the channel so the worker loop ends and supervision stops
        let _ = tokio::time::timeout(Duration::from_secs(5), handle).await;
    }
}

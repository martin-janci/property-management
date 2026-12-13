//! Background-worker supervision for the api-server.
//!
//! Houses [`spawn_background_worker`], the panic-supervised spawn adapter the
//! long-running api-server poll loops share. Kept in its own module so that
//! changes to the worker restart policy (which churn with every new worker)
//! don't touch the `services` module-declaration list in `mod.rs`.

use std::future::Future;

/// Spawn an api-server background worker loop under panic supervision.
///
/// Thin adapter over [`common::tasks::spawn_supervised`] with the restart
/// policy the long-running api-server workers share (the
/// [`SupervisorConfig::default`](common::tasks::SupervisorConfig) policy:
/// restart forever with a bounded 1s–30s exponential backoff).
///
/// The api-server spawns several detached poll loops whose `JoinHandle`
/// `main.rs` deliberately drops — the report worker, the automation worker,
/// etc. A bare `tokio::spawn(async move { loop { ticker.tick().await; … } })`
/// means a panic inside a tick (an `unwrap` on an unexpected `None`, an
/// arithmetic overflow in a formatter, a panic in a dependency) unwinds the
/// task and *silently* kills the worker for the rest of the process — the
/// `JoinError` lands in the dropped handle, so there is no log, no metric and
/// no restart. Routing every such spawn site through this adapter means such a
/// panic is caught, logged + counted (`supervised_worker_panics_total`), and
/// the loop restarted instead of being swallowed. Mirrors `reality-server`'s
/// `spawn_alert_worker` (#3995).
///
/// `make_future` is a factory re-invoked once per attempt, so capture cloneable
/// / `Arc` state and rebuild the loop future on each call.
pub fn spawn_background_worker<F, Fut>(
    name: &'static str,
    make_future: F,
) -> tokio::task::JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    common::tasks::spawn_supervised(
        name,
        make_future,
        common::tasks::SupervisorConfig::default(),
    )
}

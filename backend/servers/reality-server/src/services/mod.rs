//! Background services for reality-server.

use std::future::Future;

pub mod email;
pub mod favorite_alerts;
pub mod saved_search_alerts;
pub mod search_alert_drainer;

/// Spawn a reality-server background alert worker under panic supervision.
///
/// Thin adapter over [`common::tasks::spawn_supervised`] with the restart
/// policy the alert workers share. All three alert workers
/// (`SavedSearchAlertWorker`, `SearchAlertDrainerWorker`, `FavoriteAlertWorker`)
/// are long-running, detached poll loops whose `JoinHandle` the caller in
/// `main.rs` deliberately drops. A bare `tokio::spawn(loop { … })` means a
/// panic inside a poll iteration (an `unwrap` on an unexpected `None`, an
/// arithmetic overflow in a formatter, …) unwinds the task and *silently* kills
/// the worker for the rest of the process — the `JoinError` lands in the
/// dropped handle, so there is no log, no metric and no restart. Routing every
/// alert-worker spawn site through this adapter means such a panic is caught,
/// logged + counted (`supervised_worker_panics_total`), and the loop restarted
/// instead of being swallowed.
///
/// `make_future` is a factory re-invoked once per attempt, so capture cloneable
/// / `Arc` state and rebuild the loop future on each call.
pub fn spawn_alert_worker<F, Fut>(name: &'static str, make_future: F) -> tokio::task::JoinHandle<()>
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

pub use email::{
    build_password_reset_mailer, delivery_decision, PasswordResetMailer, ResetDelivery,
};
pub use favorite_alerts::{FavoriteAlertConfig, FavoriteAlertWorker};
pub use saved_search_alerts::{SavedSearchAlertConfig, SavedSearchAlertWorker};
pub use search_alert_drainer::{SearchAlertDrainerConfig, SearchAlertDrainerWorker};

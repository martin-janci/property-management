//! Supervision for long-running background worker loops.
//!
//! See the `fix:` commit that follows this one for the full rationale. This
//! `test:` commit introduces the characterization test together with the
//! *current* unsupervised spawn behavior, so the test demonstrably fails
//! before the fix (the panic is swallowed silently and the worker never
//! restarts).

use std::future::Future;
use std::time::Duration;
use tokio::task::JoinHandle;

/// Tuning for a supervised worker's restart policy.
#[derive(Debug, Clone, Copy)]
pub struct SupervisorConfig {
    /// Backoff before the first restart after a panic.
    pub min_backoff: Duration,
    /// Upper bound on the restart backoff.
    pub max_backoff: Duration,
    /// Maximum number of restarts before the supervisor gives up. `None` = forever.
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

/// Spawn a background worker loop.
///
/// NOTE (this `test:` commit): the body below is the *status quo* —
/// a bare `tokio::spawn` whose panic is never observed and never restarted.
/// The `fix:` commit replaces it with real supervision.
pub fn spawn_supervised<F, Fut>(
    _name: &'static str,
    mut make_future: F,
    _config: SupervisorConfig,
) -> JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        // Unsupervised: run the worker once as a detached child. If it panics,
        // the JoinError is dropped unobserved and nothing restarts the worker.
        let _ = tokio::spawn(make_future()).await;
    })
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
    /// The worker panics on its first run. Under the bare-`tokio::spawn`
    /// behavior the task dies on that panic, the `JoinError` is dropped
    /// unobserved, and the second run never happens — so the channel receive
    /// below hangs until the timeout and the test FAILS. With supervision the
    /// panic is caught, logged, counted, and the worker is restarted, so the
    /// second run fires and signals, and the test PASSES.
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
                    let _ = tx.send(n);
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
}

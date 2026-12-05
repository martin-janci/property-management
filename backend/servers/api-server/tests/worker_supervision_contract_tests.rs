//! Worker-supervision **contract test template** for api-server background
//! workers.
//!
//! # The contract
//!
//! Every long-running api-server background worker (the report worker, the
//! automation worker, the push-fanout / quiet-hours / digest / syndication
//! drains, …) runs a detached poll loop whose `JoinHandle` `main.rs`
//! deliberately drops. A bare `tokio::spawn(loop { … })` makes that spawn
//! **unsupervised**: a panic inside one poll iteration (an `unwrap` on an
//! unexpected `None`, an arithmetic overflow in a formatter, a malformed row)
//! unwinds the task and *silently* kills the worker for the rest of the
//! process — the `JoinError` lands in the dropped handle, so there is no log,
//! no metric and no restart. A single bad row can take a whole subsystem
//! offline until the next deploy with nothing in the logs to say so.
//!
//! The contract every worker spawn MUST satisfy:
//!
//! 1. a panic inside the loop is **caught**, not swallowed;
//! 2. it is **surfaced** — logged at `error` with the worker name + payload and
//!    counted via the `supervised_worker_panics_total` metric
//!    (both asserted in `common::tasks`' own unit tests, since they happen in
//!    the exact catch arm whose restart this file observes);
//! 3. the worker is **restarted** (optionally, after a bounded backoff) rather
//!    than left dead;
//! 4. a worker that returns *cleanly* is not spuriously restarted.
//!
//! The enforcement primitive is [`common::tasks::spawn_supervised`], exposed to
//! api-server workers through the thin adapter
//! [`api_server::services::spawn_supervised_worker`]. Routing a worker's spawn
//! through that adapter is what makes it satisfy the contract.
//!
//! # Template — required for every new worker route
//!
//! Every new background worker route MUST (a) spawn through
//! `api_server::services::spawn_supervised_worker` (or
//! `common::tasks::spawn_supervised` directly) and (b) assert the contract with
//! the [`worker_supervision_contract!`] macro below — invoke it once per
//! worker-spawn adapter. Copy an existing `worker_supervision_contract!(…)`
//! line; no new assertion code is needed.
//!
//! # IG3 — this test fails without the fix
//!
//! On `dev` (before the fix) `api_server::services::spawn_supervised_worker`
//! does not exist, so this file does not compile — i.e. the contract test fails
//! without the supervision wiring, which is exactly the regression guarantee we
//! want. The report worker and automation worker are its first adopters
//! (issue #3794); further worker routes add one macro line each.

/// Worker-supervision contract test template.
///
/// Generates the standard panic-is-supervised + clean-return contract tests for
/// one worker-spawn adapter. `$spawn` is the path to a
/// `fn(name, make_future) -> JoinHandle<()>` adapter over
/// [`common::tasks::spawn_supervised`] — e.g.
/// `api_server::services::spawn_supervised_worker`, which the report worker and
/// the automation worker both route through.
macro_rules! worker_supervision_contract {
    ($mod_name:ident, $spawn:path) => {
        mod $mod_name {
            use std::sync::atomic::{AtomicUsize, Ordering};
            use std::sync::Arc;
            use std::time::Duration;

            /// A supervised worker whose loop panics on its first attempt must
            /// have that panic **caught and the loop restarted**, not escape as
            /// an unobserved `JoinError` (the old fire-and-forget behaviour).
            ///
            /// The synthetic worker stands in for any real worker's poll loop:
            /// attempt 0 panics (as `report_worker::tick` /
            /// `automation_engine::run_*` could), attempt 1 returns cleanly to
            /// give the test a deterministic stop. Reaching the clean return is
            /// the proof the first-attempt panic was surfaced + restarted — and
            /// that same catch arm logged + incremented
            /// `supervised_worker_panics_total`.
            #[tokio::test]
            async fn panic_is_supervised_not_swallowed() {
                let attempts = Arc::new(AtomicUsize::new(0));
                let seen = Arc::clone(&attempts);

                let handle = $spawn("test.worker_supervision_contract.panic", move || {
                    let attempts = Arc::clone(&attempts);
                    async move {
                        if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                            // Simulate a panic inside a poll iteration. Under the
                            // old bare `tokio::spawn` this would be lost in the
                            // dropped handle and the worker would die for good.
                            panic!("simulated worker poll panic");
                        }
                        // Second attempt: return cleanly so the supervisor stops.
                    }
                });

                // The supervisor's handle resolves only once the worker returns
                // normally — which happens only on the *second* attempt. The
                // default supervisor backoff is ~1s, so 10s is a comfortable
                // ceiling for the single restart.
                let joined = tokio::time::timeout(Duration::from_secs(10), handle)
                    .await
                    .expect("supervisor did not finish within 10s (panic was not restarted?)");

                // The supervisor task itself must never panic: it absorbs the
                // worker panic rather than unwinding with it.
                joined.expect("supervisor task must not panic — it catches the worker panic");

                assert_eq!(
                    seen.load(Ordering::SeqCst),
                    2,
                    "worker should run twice: the initial panic plus exactly one restart"
                );
            }

            /// A worker that returns cleanly runs exactly once — the supervisor
            /// must treat a clean completion as "done", never restart it.
            #[tokio::test]
            async fn clean_return_runs_once_and_ends_supervision() {
                let attempts = Arc::new(AtomicUsize::new(0));
                let seen = Arc::clone(&attempts);

                let handle = $spawn("test.worker_supervision_contract.clean", move || {
                    let attempts = Arc::clone(&attempts);
                    async move {
                        attempts.fetch_add(1, Ordering::SeqCst);
                        // Return normally → supervision ends.
                    }
                });

                tokio::time::timeout(Duration::from_secs(10), handle)
                    .await
                    .expect("supervisor did not finish within 10s")
                    .expect("supervisor task must join cleanly on a clean worker return");

                assert_eq!(
                    seen.load(Ordering::SeqCst),
                    1,
                    "a cleanly-returning worker must run exactly once (no spurious restart)"
                );
            }
        }
    };
}

// === Worker-spawn adapters under contract ===========================
//
// issue #3794: the report worker and the automation worker are the first
// adopters. Both now route `ReportWorker::start` / `AutomationWorker::start`
// through `api_server::services::spawn_supervised_worker`, so exercising that
// shared adapter proves both workers satisfy the supervision contract. Future
// worker routes that introduce their own supervised-spawn adapter add one more
// `worker_supervision_contract!(…)` line here.
worker_supervision_contract!(
    report_and_automation_workers,
    api_server::services::spawn_supervised_worker
);

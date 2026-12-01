//! Supervision for long-running background worker loops.
//!
//! The implementation now lives in [`common::tasks`] so that the crates which
//! actually own the detached worker loops (`integrations`, `db`) can use it
//! without a dependency cycle — `api-core` depends on them, not the reverse.
//! This module re-exports the primitive for callers that reach for
//! `api_core::tasks::spawn_supervised`.
//!
//! See the [`common::tasks`] module docs for the full rationale.

pub use common::tasks::{spawn_supervised, SupervisorConfig};

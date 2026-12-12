//! Business logic services.

use std::future::Future;

pub mod accounting;
pub mod actions;
pub mod auth;
pub mod auth_policy;
pub mod automation_engine;
pub mod document_generation;
pub mod email;
pub mod feature_service;
pub mod id_ocr;
pub mod jwt;
pub mod notification;
pub mod notification_digest;
pub mod notification_pipeline;
pub mod oauth;
pub mod push;
pub mod quiet_hours;
pub mod quiet_hours_drain;
pub mod report_generator;
pub mod report_worker;
pub mod scheduler;
pub mod stripe;
pub mod syndication;
pub mod totp;
pub mod voice_commands;
pub mod voice_oauth;
pub mod workflow_executor;

pub use accounting::AccountingService;
pub use auth::AuthService;
pub use auth_policy::{AuthPolicyEnforcer, AuthPolicyError};
pub use automation_engine::{AutomationEngine, AutomationWorker, AutomationWorkerConfig};
#[allow(unused_imports)]
pub use document_generation::DocumentGenerationService;
pub use email::EmailService;
pub use feature_service::FeatureService;
pub use jwt::JwtService;
#[allow(unused_imports)]
pub use notification::{NotificationService, NotificationServiceConfig};
pub use notification_digest::{NotificationDigestConfig, NotificationDigestWorker};
#[allow(unused_imports)]
pub use notification_pipeline::{
    NotificationPipeline, PipelineConfig, PreferenceRouter, SmtpEmailAdapter,
};
pub use oauth::{OAuthService, OAuthServiceError};
#[allow(unused_imports)]
pub use push::{
    ApnsConfig, ApnsHttpAdapter, CombinedPushAdapter, FcmConfig, FcmHttpAdapter, PushFanoutConfig,
    PushFanoutWorker,
};
#[allow(unused_imports)]
pub use quiet_hours_drain::{QuietHoursDrainConfig, QuietHoursDrainWorker};
pub use report_worker::{ReportWorker, ReportWorkerConfig};
pub use scheduler::{Scheduler, SchedulerConfig};
pub use syndication::SyndicationService;
pub use totp::TotpService;
pub use voice_commands::VoiceCommandProcessor;
pub use workflow_executor::{WorkflowEvent, WorkflowExecutor};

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

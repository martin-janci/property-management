//! Saved-search alert email/push **transport drainer** — BIT-139 (Epic 16,
//! issue #983 follow-up).
//!
//! The saved-search matching engine ([`super::SavedSearchAlertWorker`]) enqueues
//! `search_alert_queue` rows and the portal surfaces them as an in-app feed
//! (`GET /api/v1/saved-searches/alerts`). Until now that in-app pull was the
//! *only* delivery channel — reality-server had no email/push transport.
//!
//! This background worker drains the same queue out-of-band: for each alert it
//! has not yet delivered it dispatches an email to the owning user and a push
//! notification to each of their registered devices (`device_push_tokens`), then
//! records delivery in `notified_at` (migration 00195). That column is tracked
//! independently of `status` — which belongs to the in-app read channel — so the
//! drainer never re-sends on every poll and never clobbers the unread badge.
//!
//! **Transports:** pluggable behind the [`AlertEmailTransport`] /
//! [`AlertPushTransport`] traits, defaulting to logging stubs
//! ([`LogEmailTransport`] / [`LogPushTransport`]). reality-server has no real
//! email service wired yet, so the stubs let the full drain → device-token
//! fan-out pipeline land and be exercised by tests now; a real SMTP/FCM/APNs
//! adapter can be injected later via
//! [`SearchAlertDrainerWorker::with_transports`] without touching the loop.
//!
//! Crucially, a stub is **not** a delivery: every transport returns an
//! [`AlertDelivery`], and the stubs return [`AlertDelivery::Skipped`] (nothing
//! was sent) rather than a success. The drainer marks a row `notified_at` only
//! when some transport returns [`AlertDelivery::Sent`]; a transport `Err`
//! records a retryable failure; a stub-only pass (nothing sent, nothing failed)
//! leaves the row pending so a real adapter injected later still delivers it.
//! This keeps the queue from silently draining to `/dev/null` while the stubs
//! are in place.
//!
//! **Cross-tenant note:** the drainer runs service-role (no `app.current_user_id`
//! on its connections). `search_alert_queue` / `portal_saved_searches` / `users`
//! are not RLS-gated, and `device_push_tokens` exposes a service-role SELECT
//! policy. Every row carries its *own* owner's contact details and we fan tokens
//! out strictly by that row's `user_id`, so one user's alert can never be
//! delivered to another user's address or device.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use common::i18n::{I18nResolver, Locale as I18nLocale, MessageKey};
use db::models::user::Locale;
use db::repositories::{DevicePushTokenRepository, RealityPortalRepository};
use db::DbPool;
use tokio::time::interval;
use tracing::Instrument;

/// Process-wide i18n resolver for alert copy. Built once (parses the embedded
/// Fluent bundles) and shared across every alert render.
fn alert_i18n() -> &'static I18nResolver {
    static RESOLVER: OnceLock<I18nResolver> = OnceLock::new();
    RESOLVER.get_or_init(I18nResolver::new)
}

/// A composed alert notification, ready to hand to a transport.
#[derive(Debug, Clone)]
pub struct AlertNotification {
    pub subject: String,
    pub body: String,
    /// Recipient locale (`sk` | `cs` | `de` | `en`) the copy was rendered in.
    pub locale: String,
}

impl AlertNotification {
    /// Compose a fully localized subject + body for the recipient's `locale`,
    /// given how many new listings matched (`count`, always ≥ 1 when an alert is
    /// enqueued) and the saved-search `name`.
    ///
    /// `locale` is the recipient's carried locale string (`u.locale`), which may
    /// be absent — [`Locale::parse`] normalizes it to one of the supported
    /// languages (sk, cs, de, en) and falls back to English for an absent or
    /// unrecognized value. The subject and body copy — including count-based
    /// plural forms — is rendered from the shared Fluent i18n layer
    /// (`common::i18n`, keys `search-alert-subject` / `search-alert-body`), so
    /// translators own the wording rather than it being hardcoded here.
    pub fn localized(locale: Option<&str>, count: usize, name: &str) -> Self {
        let loc = Locale::parse(locale.unwrap_or_default());
        let i18n_locale = match loc {
            Locale::Slovak => I18nLocale::Sk,
            Locale::Czech => I18nLocale::Cs,
            Locale::German => I18nLocale::De,
            Locale::English => I18nLocale::En,
        };

        let resolver = alert_i18n();
        let count_arg: &[(&str, i64)] = &[("count", count as i64)];
        let name_arg: &[(&str, &str)] = &[("name", name)];
        let subject = resolver.get_with_plural_args(
            i18n_locale,
            MessageKey::SearchAlertSubject,
            count_arg,
            name_arg,
        );
        let body = resolver.get_with_plural_args(
            i18n_locale,
            MessageKey::SearchAlertBody,
            count_arg,
            name_arg,
        );

        Self {
            subject,
            body,
            locale: loc.as_str().to_string(),
        }
    }
}

/// Outcome of handing a notification to a transport.
///
/// A transport can succeed in two distinct ways, and the drainer must tell them
/// apart: a real adapter that actually dispatched the message returns
/// [`Sent`](AlertDelivery::Sent), whereas a no-op stub that only logged returns
/// [`Skipped`](AlertDelivery::Skipped). Only `Sent` is a delivery — `Skipped`
/// must never cause the alert to be marked `notified_at`, or a deployment
/// without a real transport would silently drop every alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertDelivery {
    /// The notification was actually handed to a real email/push service.
    Sent,
    /// The transport is a no-op stub (no real service wired); nothing was
    /// delivered, so the alert must stay pending for a later real transport.
    Skipped,
}

/// Email side of the drainer's transport. The default is a logging stub; a real
/// SMTP-backed adapter can be injected via
/// [`SearchAlertDrainerWorker::with_transports`].
#[async_trait]
pub trait AlertEmailTransport: Send + Sync {
    /// Deliver `notification` to `to_email`. Return [`AlertDelivery::Sent`] when
    /// the message was actually dispatched and [`AlertDelivery::Skipped`] when
    /// the transport is a no-op stub. `Err` is a transient failure: the drainer
    /// records an attempt and retries on a later poll.
    async fn send_email(
        &self,
        to_email: &str,
        to_name: &str,
        notification: &AlertNotification,
    ) -> Result<AlertDelivery, String>;
}

/// Push side of the drainer's transport (one call per device token).
#[async_trait]
pub trait AlertPushTransport: Send + Sync {
    /// Deliver `notification` to one device `token`. Return value semantics
    /// mirror [`AlertEmailTransport::send_email`].
    async fn send_push(
        &self,
        token: &str,
        platform: &str,
        notification: &AlertNotification,
    ) -> Result<AlertDelivery, String>;
}

/// Logging email stub — records what *would* be sent, but delivers nothing.
/// Used until a real email service is wired into reality-server; returns
/// [`AlertDelivery::Skipped`] so the drainer never marks the alert delivered.
pub struct LogEmailTransport;

#[async_trait]
impl AlertEmailTransport for LogEmailTransport {
    async fn send_email(
        &self,
        to_email: &str,
        _to_name: &str,
        notification: &AlertNotification,
    ) -> Result<AlertDelivery, String> {
        tracing::info!(
            target: "bg.search_alert_drainer",
            to = %to_email,
            subject = %notification.subject,
            "[BIT-139] (stub) email alert NOT delivered — no real email transport wired"
        );
        Ok(AlertDelivery::Skipped)
    }
}

/// Logging push stub — records what *would* be sent per device token, but
/// delivers nothing. Returns [`AlertDelivery::Skipped`].
pub struct LogPushTransport;

#[async_trait]
impl AlertPushTransport for LogPushTransport {
    async fn send_push(
        &self,
        token: &str,
        platform: &str,
        notification: &AlertNotification,
    ) -> Result<AlertDelivery, String> {
        // Never log the full token (a credential): a short prefix is enough to
        // correlate without leaking it into logs.
        let token_prefix: String = token.chars().take(8).collect();
        tracing::info!(
            target: "bg.search_alert_drainer",
            platform = %platform,
            token_prefix = %token_prefix,
            subject = %notification.subject,
            "[BIT-139] (stub) push alert NOT delivered — no real push transport wired"
        );
        Ok(AlertDelivery::Skipped)
    }
}

/// Select the saved-search alert **push** transport from the environment.
///
/// This mirrors [`crate::services::email::build_alert_email_transport`] so both
/// of the drainer's delivery channels are wired the same way — through an
/// env-driven builder that returns a real transport when a provider is
/// configured and the logging stub ([`LogPushTransport`], which reports
/// [`AlertDelivery::Skipped`] so alerts stay pending) otherwise — instead of the
/// push side being a bare `Arc::new(LogPushTransport)` hardcoded at the
/// `main.rs` call site. Centralizing the decision here gives push the same
/// single, documented seam the email channel already has.
///
/// reality-server has **no** push provider wired today, by design:
/// - the FCM (HTTP v1) and APNs (HTTP/2) adapters live in the `api-server`
///   binary crate (`api_server::services::push`, ~3k LOC), so they cannot be
///   imported across the crate boundary from here, and
/// - the alternative — handing jobs to `api-server`'s Redis `push_fanout_queue`
///   — needs a Redis dependency reality-server deliberately does not carry yet
///   (see the deferred shared-store notes in `state.rs`).
///
/// Until a real adapter lands this returns the logging stub, and the drainer
/// correctly leaves every alert pending rather than silently dropping it (email
/// still delivers over SMTP when `SMTP_*` is configured). Wiring a real push
/// transport later is a one-line swap here, exactly like the email side.
pub fn build_alert_push_transport() -> Arc<dyn AlertPushTransport> {
    tracing::info!(
        "No push provider wired for reality-server; saved-search alert push \
         notifications stay pending (email still delivers over SMTP when configured)"
    );
    Arc::new(LogPushTransport)
}

/// Configuration for the saved-search alert transport drainer.
#[derive(Debug, Clone)]
pub struct SearchAlertDrainerConfig {
    pub enabled: bool,
    pub poll_interval_secs: u64,
    /// Max alerts drained per poll.
    pub batch_size: i64,
    /// Give up retrying a row after this many failed delivery attempts.
    pub max_attempts: i32,
}

impl Default for SearchAlertDrainerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_interval_secs: 60,
            batch_size: 100,
            max_attempts: 5,
        }
    }
}

impl SearchAlertDrainerConfig {
    /// Build from environment:
    /// - `SEARCH_ALERT_DRAINER_ENABLED` (default `true`)
    /// - `SEARCH_ALERT_DRAINER_INTERVAL_SECS` (default `60`)
    /// - `SEARCH_ALERT_DRAINER_BATCH_SIZE` (default `100`)
    /// - `SEARCH_ALERT_DRAINER_MAX_ATTEMPTS` (default `5`)
    pub fn from_env() -> Self {
        let default = Self::default();
        let enabled = std::env::var("SEARCH_ALERT_DRAINER_ENABLED")
            .map(|v| v != "false" && v != "0")
            .unwrap_or(default.enabled);
        let poll_interval_secs = std::env::var("SEARCH_ALERT_DRAINER_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default.poll_interval_secs);
        let batch_size = std::env::var("SEARCH_ALERT_DRAINER_BATCH_SIZE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default.batch_size);
        let max_attempts = std::env::var("SEARCH_ALERT_DRAINER_MAX_ATTEMPTS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default.max_attempts);
        Self {
            enabled,
            poll_interval_secs,
            batch_size,
            max_attempts,
        }
    }

    /// Poll cadence as a `Duration`, guaranteed non-zero.
    ///
    /// `tokio::time::interval` panics on a zero period, so a misconfigured
    /// `SEARCH_ALERT_DRAINER_INTERVAL_SECS=0` (which [`from_env`] parses as a
    /// valid `0`) must never reach it. Floor at 1s.
    ///
    /// [`from_env`]: SearchAlertDrainerConfig::from_env
    fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_interval_secs.max(1))
    }
}

/// Background worker that drains undelivered `search_alert_queue` rows to email
/// and push transports.
pub struct SearchAlertDrainerWorker {
    repo: RealityPortalRepository,
    push_tokens: DevicePushTokenRepository,
    /// Held for a small read-only observability probe: after a failure is
    /// recorded (via `repo`), the drainer reads the row's new `notify_attempts`
    /// to detect — and loudly log — the attempt that exhausts the retry budget,
    /// so a permanently-undeliverable alert is never dropped silently.
    pool: DbPool,
    email: Arc<dyn AlertEmailTransport>,
    push: Arc<dyn AlertPushTransport>,
    config: SearchAlertDrainerConfig,
}

impl SearchAlertDrainerWorker {
    /// Construct with the default logging stubs (no real email/push service).
    pub fn new(db: DbPool, config: SearchAlertDrainerConfig) -> Self {
        Self::with_transports(
            db,
            config,
            Arc::new(LogEmailTransport),
            Arc::new(LogPushTransport),
        )
    }

    /// Construct with explicit transports — used by tests and, later, by
    /// production wiring once real SMTP/FCM/APNs adapters exist.
    pub fn with_transports(
        db: DbPool,
        config: SearchAlertDrainerConfig,
        email: Arc<dyn AlertEmailTransport>,
        push: Arc<dyn AlertPushTransport>,
    ) -> Self {
        Self {
            repo: RealityPortalRepository::new(db.clone()),
            push_tokens: DevicePushTokenRepository::new(db.clone()),
            pool: db,
            email,
            push,
            config,
        }
    }

    /// Spawn the background task and return its `JoinHandle`.
    pub fn start(self) -> tokio::task::JoinHandle<()> {
        let poll_secs = self.config.poll_interval_secs;
        // Supervised, not a bare `tokio::spawn`: `main.rs` drops this handle, so
        // a panic in the poll loop would otherwise silently kill the worker for
        // the process lifetime. `spawn_alert_worker` catches + logs + restarts.
        let worker = Arc::new(self);
        crate::services::spawn_alert_worker("bg.search_alert_drainer", move || {
            let worker = Arc::clone(&worker);
            async move {
                if !worker.config.enabled {
                    tracing::info!("[BIT-139] SearchAlertDrainerWorker disabled — not starting");
                    return;
                }
                tracing::info!(
                    poll_interval_secs = worker.config.poll_interval_secs,
                    batch_size = worker.config.batch_size,
                    "[BIT-139] SearchAlertDrainerWorker started"
                );
                let mut ticker = interval(worker.config.poll_interval());
                loop {
                    ticker.tick().await;
                    worker.run_once().await;
                }
            }
            .instrument(tracing::info_span!(
                "bg.search_alert_drainer",
                poll_secs = poll_secs
            ))
        })
    }

    /// One drain pass. Returns the number of alerts marked delivered (handy for
    /// tests; ignored by the loop).
    pub async fn run_once(&self) -> usize {
        let alerts = match self
            .repo
            .list_undelivered_search_alerts(self.config.batch_size, self.config.max_attempts)
            .await
        {
            Ok(a) => a,
            Err(e) => {
                tracing::error!(error = %e, "[BIT-139] failed to list undelivered alerts");
                return 0;
            }
        };

        let mut delivered = 0usize;
        let mut pending = 0usize;
        let mut abandoned = 0usize;
        for alert in alerts {
            let count = alert.matching_listing_ids.len();
            let notification = AlertNotification::localized(
                alert.recipient_locale.as_deref(),
                count,
                &alert.saved_search_name,
            );

            // Track the two outcomes that decide the row's fate separately:
            //  - `any_sent`  — a real transport actually delivered the alert.
            //  - `any_error` — a real transport was tried and failed (retryable).
            // A no-op stub returns `Skipped`, which is neither: it must not mark
            // the row delivered and must not burn the retry budget.
            let mut any_sent = false;
            let mut any_error = false;

            match self
                .email
                .send_email(&alert.recipient_email, &alert.recipient_name, &notification)
                .await
            {
                Ok(AlertDelivery::Sent) => any_sent = true,
                Ok(AlertDelivery::Skipped) => {}
                Err(e) => {
                    any_error = true;
                    tracing::warn!(
                        alert_id = %alert.id, error = %e,
                        "[BIT-139] email transport failed"
                    );
                }
            }

            // Push fan-out: strictly this row's owner's tokens (service-role read).
            match self.push_tokens.get_tokens_for_user(alert.user_id).await {
                Ok(tokens) => {
                    for tok in &tokens {
                        match self
                            .push
                            .send_push(&tok.token, &tok.platform, &notification)
                            .await
                        {
                            Ok(AlertDelivery::Sent) => any_sent = true,
                            Ok(AlertDelivery::Skipped) => {}
                            Err(e) => {
                                any_error = true;
                                tracing::warn!(
                                    alert_id = %alert.id, error = %e,
                                    "[BIT-139] push transport failed for a device"
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    any_error = true;
                    tracing::warn!(
                        alert_id = %alert.id, error = %e,
                        "[BIT-139] failed to load device tokens"
                    );
                }
            }

            match drain_outcome(any_sent, any_error) {
                DrainOutcome::MarkDelivered => {
                    if let Err(e) = self.repo.mark_search_alert_notified(alert.id).await {
                        tracing::error!(alert_id = %alert.id, error = %e, "[BIT-139] mark-notified failed");
                    } else {
                        delivered += 1;
                    }
                }
                DrainOutcome::RecordFailure => {
                    if let Err(e) = self.repo.record_search_alert_notify_failure(alert.id).await {
                        tracing::error!(alert_id = %alert.id, error = %e, "[BIT-139] record-failure failed");
                    } else if self.failure_exhausted_budget(alert.id).await {
                        // This failure pushed `notify_attempts` to the budget: the
                        // row now drops out of `list_undelivered_search_alerts`
                        // forever. Surface it at error level so a permanently
                        // undelivered alert is observable/alertable rather than
                        // silently lost.
                        abandoned += 1;
                        tracing::error!(
                            alert_id = %alert.id,
                            user_id = %alert.user_id,
                            max_attempts = self.config.max_attempts,
                            "[BIT-139] saved-search alert permanently abandoned — delivery \
                             attempts exhausted; it will NOT be retried and was never delivered"
                        );
                    }
                }
                // Nothing was sent and nothing failed — only no-op stubs ran.
                // Leave the row untouched (still pending, attempts unchanged) so
                // a real transport injected later still delivers it.
                DrainOutcome::LeavePending => pending += 1,
            }
        }

        if delivered > 0 {
            tracing::info!(delivered, "[BIT-139] saved-search alerts delivered");
        }
        if pending > 0 {
            tracing::warn!(
                pending,
                "[BIT-139] saved-search alerts left pending — no real transport delivered them \
                 (stub transports configured); they will be retried on the next poll"
            );
        }
        if abandoned > 0 {
            tracing::error!(
                abandoned,
                "[BIT-139] saved-search alerts permanently abandoned this pass — delivery \
                 attempts exhausted; these alerts were never delivered and will not be retried"
            );
        }
        delivered
    }

    /// Read back a row's `notify_attempts` after a failure was recorded and
    /// report whether that failure exhausted the retry budget — i.e. the row
    /// will no longer be returned by
    /// [`RealityPortalRepository::list_undelivered_search_alerts`].
    ///
    /// A read-only observability probe kept local to the drainer: the business
    /// write (`notify_attempts += 1`) stays in the repository; this only reads
    /// the resulting count so the terminal give-up can be surfaced loudly. On a
    /// read error it conservatively returns `false` rather than fabricating an
    /// abandonment — the underlying failure is already logged on the write path.
    async fn failure_exhausted_budget(&self, alert_id: uuid::Uuid) -> bool {
        match sqlx::query_scalar::<_, i32>(
            "SELECT notify_attempts FROM search_alert_queue WHERE id = $1",
        )
        .bind(alert_id)
        .fetch_optional(&self.pool)
        .await
        {
            Ok(Some(attempts_after)) => {
                is_terminal_failure(attempts_after, self.config.max_attempts)
            }
            Ok(None) => false,
            Err(e) => {
                tracing::warn!(
                    alert_id = %alert_id, error = %e,
                    "[BIT-139] could not read notify_attempts for exhaustion check"
                );
                false
            }
        }
    }
}

/// What to do with one alert row after all its transports have been tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrainOutcome {
    /// At least one real transport delivered — mark the row `notified_at`.
    MarkDelivered,
    /// A real transport was tried and failed — record a retryable attempt.
    RecordFailure,
    /// Only no-op stubs ran (nothing sent, nothing failed) — leave the row
    /// pending so a real transport can deliver it on a later pass.
    LeavePending,
}

/// Decide a row's fate from the two transport signals. A real delivery wins
/// outright; otherwise a genuine error is retried; otherwise (stub-only) the
/// row is preserved untouched. Kept pure so it is unit-testable without a DB.
fn drain_outcome(any_sent: bool, any_error: bool) -> DrainOutcome {
    if any_sent {
        DrainOutcome::MarkDelivered
    } else if any_error {
        DrainOutcome::RecordFailure
    } else {
        DrainOutcome::LeavePending
    }
}

/// Whether the failure just recorded *exhausted* the row's retry budget.
///
/// `attempts_after` is the row's `notify_attempts` read back *after* the failure
/// was recorded. Once it reaches `max_attempts` the row drops out of
/// [`RealityPortalRepository::list_undelivered_search_alerts`] forever and is
/// never retried. Surfacing that moment is the fix for the silent
/// attempt-exhaustion drop: the permanent abandonment is logged at error level
/// instead of the alert quietly vanishing from the queue. Kept pure so it is
/// unit-testable without a DB.
fn is_terminal_failure(attempts_after: i32, max_attempts: i32) -> bool {
    attempts_after >= max_attempts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_outcome_marks_delivered_only_on_a_real_send() {
        // A real delivery wins, even alongside an error on another channel.
        assert_eq!(drain_outcome(true, false), DrainOutcome::MarkDelivered);
        assert_eq!(drain_outcome(true, true), DrainOutcome::MarkDelivered);
        // A genuine error with no delivery is retried.
        assert_eq!(drain_outcome(false, true), DrainOutcome::RecordFailure);
        // Nothing sent, nothing failed (stub-only) must NOT mark delivered — the
        // row is left pending for a real transport later. This is the fix.
        assert_eq!(drain_outcome(false, false), DrainOutcome::LeavePending);
    }

    #[test]
    fn terminal_failure_fires_only_once_the_budget_is_exhausted() {
        // `attempts_after` is read back after the failure is recorded. With a
        // 5-attempt budget, counts 1..=4 are still retryable; once it reaches 5
        // (== max_attempts) the row drops out of the drain query forever and the
        // permanent abandonment MUST be surfaced instead of silently dropped.
        // This is the attempt-exhaustion silent-drop fix.
        assert!(!is_terminal_failure(1, 5));
        assert!(!is_terminal_failure(4, 5));
        assert!(is_terminal_failure(5, 5));
        // Defensive: a row already over budget is still terminal.
        assert!(is_terminal_failure(6, 5));
        // A 1-attempt budget abandons on the very first recorded failure.
        assert!(is_terminal_failure(1, 1));
    }

    #[tokio::test]
    async fn logging_stubs_report_skipped_not_sent() {
        // The default stubs log but deliver nothing, so they must report
        // `Skipped` — never a success the drainer would mistake for delivery.
        let n = AlertNotification::localized(Some("en"), 1, "S");
        assert_eq!(
            LogEmailTransport
                .send_email("to@test.sk", "To", &n)
                .await
                .unwrap(),
            AlertDelivery::Skipped
        );
        assert_eq!(
            LogPushTransport.send_push("tok", "fcm", &n).await.unwrap(),
            AlertDelivery::Skipped
        );
    }

    #[tokio::test]
    async fn built_push_transport_is_the_skipping_stub() {
        // reality-server has no push provider wired, so the env-driven builder
        // must return a transport that reports `Skipped` — never a false `Sent`
        // the drainer would mistake for delivery. This keeps the "leave pending,
        // never silently drop" contract intact while the push adapter is out of
        // scope, and mirrors how `build_alert_email_transport` falls back to its
        // logging stub when SMTP is unconfigured.
        let transport = build_alert_push_transport();
        let n = AlertNotification::localized(Some("en"), 1, "S");
        assert_eq!(
            transport.send_push("tok", "fcm", &n).await.unwrap(),
            AlertDelivery::Skipped
        );
    }

    #[test]
    fn poll_interval_is_floored_to_avoid_zero_period_panic() {
        // A zero period would panic inside `tokio::time::interval`; the config
        // must floor it so a `SEARCH_ALERT_DRAINER_INTERVAL_SECS=0` misconfig
        // never crashes the worker task.
        let cfg = SearchAlertDrainerConfig {
            poll_interval_secs: 0,
            ..SearchAlertDrainerConfig::default()
        };
        assert_eq!(cfg.poll_interval(), Duration::from_secs(1));

        // A valid value passes through unchanged.
        let cfg = SearchAlertDrainerConfig {
            poll_interval_secs: 45,
            ..SearchAlertDrainerConfig::default()
        };
        assert_eq!(cfg.poll_interval(), Duration::from_secs(45));
    }

    #[test]
    fn absent_or_unknown_locale_falls_back_to_english() {
        for loc in [None, Some(""), Some("xx"), Some("fr")] {
            let n = AlertNotification::localized(loc, 3, "Byty BA");
            assert_eq!(n.locale, "en", "locale {loc:?} should fall back to en");
            assert!(n.subject.contains("new listings match"), "{}", n.subject);
        }
    }

    #[test]
    fn each_supported_language_renders_its_own_copy() {
        // (locale-in, normalized code, a substring unique to that language)
        let cases = [
            ("sk", "sk", "uloženému hľadaniu"),
            ("cs", "cs", "uloženému hledání"),
            ("de", "de", "gespeicherten Suche"),
            ("en", "en", "saved search"),
        ];
        for (input, code, needle) in cases {
            let n = AlertNotification::localized(Some(input), 2, "Test");
            assert_eq!(n.locale, code);
            assert!(
                n.subject.contains(needle),
                "{code} subject missing {needle:?}: {}",
                n.subject
            );
            assert!(!n.body.is_empty());
            // Never leak English copy into a non-English notification.
            if code != "en" {
                assert!(
                    !n.subject.contains("saved search") && !n.body.contains("Open the app"),
                    "{code} copy still English: {} / {}",
                    n.subject,
                    n.body
                );
            }
        }
    }

    #[test]
    fn count_based_plural_forms_are_selected() {
        // English: singular verb/noun at 1, plural otherwise.
        let one = AlertNotification::localized(Some("en"), 1, "S");
        assert!(
            one.subject.contains("1 new listing matches"),
            "{}",
            one.subject
        );
        assert!(one.body.contains("view it."), "{}", one.body);
        let many = AlertNotification::localized(Some("en"), 5, "S");
        assert!(
            many.subject.contains("5 new listings match"),
            "{}",
            many.subject
        );
        assert!(many.body.contains("view them."), "{}", many.body);

        // Slovak three-bucket noun declension: 1 / 2–4 / 5+.
        assert!(AlertNotification::localized(Some("sk"), 1, "S")
            .subject
            .contains("nový inzerát"));
        assert!(AlertNotification::localized(Some("sk"), 3, "S")
            .subject
            .contains("nové inzeráty"));
        assert!(AlertNotification::localized(Some("sk"), 9, "S")
            .subject
            .contains("nových inzerátov"));

        // Czech three-bucket noun declension: 1 / 2–4 / 5+.
        assert!(AlertNotification::localized(Some("cs"), 1, "S")
            .subject
            .contains("nový inzerát"));
        assert!(AlertNotification::localized(Some("cs"), 4, "S")
            .subject
            .contains("nové inzeráty"));
        assert!(AlertNotification::localized(Some("cs"), 12, "S")
            .subject
            .contains("nových inzerátů"));

        // German two-bucket.
        assert!(AlertNotification::localized(Some("de"), 1, "S")
            .subject
            .contains("neues Inserat passt"));
        assert!(AlertNotification::localized(Some("de"), 6, "S")
            .subject
            .contains("neue Inserate passen"));
    }
}

//! Background scheduler service for periodic tasks (Epic 106).
//!
//! Handles scheduled announcements publishing, vote management, reminders,
//! and session cleanup.

use db::repositories::{
    AnnouncementRepository, ESignatureNonceRepository, FinancialRepository, LayoutRepository,
    LeaseRepository, MeterRepository, OAuthTokenEventRepository, PlatformAdminRepository,
    ReportScheduleRepository, SessionRepository, SignatureRequestRepository,
    UnitResidentRepository, UserRepository, VoteRepository,
};
use db::DbPool;
use integrations::LightweightProvider;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{interval, MissedTickBehavior};
use tracing::Instrument;

use super::notification::{NotificationService, NotificationServiceConfig};
use super::EmailService;

/// Retention/prune scheduled jobs (`support_tooling_events`,
/// `layout_change_events`) extracted into their own module to keep this file
/// focused on the core tick loop. The submodule attaches its jobs to
/// `Scheduler` via a dedicated `impl Scheduler` block; behaviour is identical
/// to the previous inline implementation.
mod retention;

/// Vote-lifecycle scheduled jobs (activate/close/remind) extracted into their
/// own module to keep this file focused on the core tick loop. Like
/// [`retention`], the submodule attaches its jobs to `Scheduler` via a
/// dedicated `impl Scheduler` block; behaviour is identical to the previous
/// inline implementation.
mod votes;

/// Account / lease lifecycle jobs: GDPR erasure after the grace period and
/// lease expiry (gap audit R6 P1-5, P2-13).
mod lifecycle;

/// Per-signer minimum interval between reminder emails sent by the
/// background scheduler. Prevents the every-60s scheduler tick from
/// spamming the same signer for the entire reminder window.
const SIGNATURE_REMINDER_MIN_INTERVAL_HOURS: i64 = 12;

/// Scheduler service configuration.
#[derive(Clone)]
pub struct SchedulerConfig {
    /// Interval between scheduler runs (in seconds).
    pub interval_secs: u64,
    /// Whether the scheduler is enabled.
    pub enabled: bool,
    /// Days before vote end to send reminder (default: 1).
    pub vote_reminder_days_before: i64,
    /// Days before meter reading due to send reminder (default: 3).
    pub meter_reminder_days_before: i64,
    /// Days before payment due to send reminder (default: 7).
    pub payment_reminder_days_before: i64,
    /// Days before signature request expiry to send reminder (default: 3).
    pub signature_reminder_days_before: i64,
    /// Maximum age (in days) a pinned announcement is kept pinned before the
    /// scheduler auto-unpins it (default: 30, issue #972.7).
    pub pin_max_age_days: i64,
    /// Grace period (in days) after `due_date` before an invoice is
    /// transitioned to `overdue` (default: 0 — transition on the due date).
    pub overdue_grace_period_days: i64,
    /// Retention window (in days) for the append-only `support_tooling_events`
    /// admin-audit trail before the daily prune deletes aged rows (issue #2531,
    /// default: 730 — 24 months, matching the SQL-layer default).
    pub support_tooling_retention_days: i64,
    /// Retention window (in days) for the append-only `layout_change_events`
    /// layout-publish trail before the daily prune deletes aged rows (issue
    /// #2563, default: 730 — 24 months, matching the SQL-layer default).
    pub layout_change_events_retention_days: i64,
    /// Retention window (in days) for the `oauth_token_events` token-usage
    /// analytics table before the daily prune deletes aged rows (Epic 10A,
    /// #2628, default: 90). Shorter than the audit-trail windows above: these
    /// rows back a rolling ecosystem-health dashboard (typically a 30-day
    /// look-back), so 90 days keeps a comfortable margin while bounding growth
    /// on the hot OAuth issuance path.
    pub oauth_token_events_retention_days: i64,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            interval_secs: 60, // Check every minute
            enabled: true,
            vote_reminder_days_before: 1,
            meter_reminder_days_before: 3,
            payment_reminder_days_before: 7,
            signature_reminder_days_before: 3,
            pin_max_age_days: 30,
            overdue_grace_period_days: 0,
            support_tooling_retention_days: 730,
            layout_change_events_retention_days: 730,
            oauth_token_events_retention_days: 90,
        }
    }
}

/// Metrics for scheduler operations.
#[derive(Debug, Default)]
pub struct SchedulerMetrics {
    pub announcements_published: u64,
    pub announcements_unpinned: u64,
    pub votes_activated: u64,
    pub votes_closed: u64,
    pub vote_reminders_sent: u64,
    pub meter_reminders_sent: u64,
    pub payment_reminders_sent: u64,
    pub invoices_transitioned_to_overdue: u64,
    pub signature_reminders_sent: u64,
    pub signature_requests_expired: u64,
    pub sessions_cleaned: u64,
    pub login_attempts_cleaned: u64,
    /// Report schedules fired by the due-work consumer (issue #2303).
    pub report_schedules_fired: u64,
    /// Aged `support_tooling_events` rows pruned by the daily retention job
    /// (issue #2531).
    pub support_tooling_events_pruned: u64,
    /// Aged `layout_change_events` rows pruned by the daily retention job
    /// (issue #2563).
    pub layout_change_events_pruned: u64,
    /// Aged `oauth_token_events` rows pruned by the daily retention job
    /// (Epic 10A, #2628).
    pub oauth_token_events_pruned: u64,
    /// Accounts anonymized after their GDPR deletion grace period elapsed.
    pub accounts_anonymized: u64,
    /// Active leases flipped to `expired` after their end date.
    pub leases_expired: u64,
    pub errors: u64,
}

/// Background scheduler for periodic tasks.
pub struct Scheduler {
    pool: DbPool,
    announcement_repo: AnnouncementRepository,
    vote_repo: VoteRepository,
    session_repo: SessionRepository,
    meter_repo: MeterRepository,
    unit_resident_repo: UnitResidentRepository,
    signature_request_repo: SignatureRequestRepository,
    e_signature_nonce_repo: ESignatureNonceRepository,
    financial_repo: FinancialRepository,
    report_schedule_repo: ReportScheduleRepository,
    platform_admin_repo: PlatformAdminRepository,
    layout_repo: LayoutRepository,
    oauth_token_event_repo: OAuthTokenEventRepository,
    user_repo: UserRepository,
    lease_repo: LeaseRepository,
    notification_service: Arc<NotificationService>,
    email_service: EmailService,
    /// Gap audit 3.1: automation engine for scheduler-originated events
    /// (scheduled vote start/end, invoices becoming overdue). `None` in tests.
    automation: Option<crate::services::AutomationEngine>,
    config: SchedulerConfig,
    metrics: std::sync::Mutex<SchedulerMetrics>,
    /// Timestamp of the last successful `support_tooling_events` retention
    /// prune, used to enforce the daily cadence across the ~60s tick loop
    /// (issue #2531). `None` until the first prune runs.
    last_support_tooling_prune_at: std::sync::Mutex<Option<chrono::DateTime<chrono::Utc>>>,
    /// Timestamp of the last successful `layout_change_events` retention prune,
    /// used to enforce the daily cadence across the ~60s tick loop (issue
    /// #2563). `None` until the first prune runs.
    last_layout_change_events_prune_at: std::sync::Mutex<Option<chrono::DateTime<chrono::Utc>>>,
    /// Timestamp of the last successful `oauth_token_events` retention prune,
    /// used to enforce the daily cadence across the ~60s tick loop (Epic 10A,
    /// #2628). `None` until the first prune runs.
    last_oauth_token_events_prune_at: std::sync::Mutex<Option<chrono::DateTime<chrono::Utc>>>,
}

impl Scheduler {
    /// Create a new scheduler.
    pub fn new(
        pool: DbPool,
        announcement_repo: AnnouncementRepository,
        config: SchedulerConfig,
    ) -> Self {
        let email_service = EmailService::development();
        let notification_service = Arc::new(NotificationService::new(
            pool.clone(),
            email_service.clone(),
            NotificationServiceConfig::default(),
        ));

        Self {
            vote_repo: VoteRepository::new(pool.clone()),
            session_repo: SessionRepository::new(pool.clone()),
            meter_repo: MeterRepository::new(pool.clone()),
            unit_resident_repo: UnitResidentRepository::new(pool.clone()),
            signature_request_repo: SignatureRequestRepository::new(pool.clone()),
            e_signature_nonce_repo: ESignatureNonceRepository::new(pool.clone()),
            financial_repo: FinancialRepository::new(pool.clone()),
            report_schedule_repo: ReportScheduleRepository::new(pool.clone()),
            platform_admin_repo: PlatformAdminRepository::new(pool.clone()),
            layout_repo: LayoutRepository::new(),
            oauth_token_event_repo: OAuthTokenEventRepository::new(pool.clone()),
            user_repo: UserRepository::new(pool.clone()),
            lease_repo: LeaseRepository::new(pool.clone()),
            pool,
            announcement_repo,
            notification_service,
            email_service,
            automation: None,
            config,
            metrics: std::sync::Mutex::new(SchedulerMetrics::default()),
            last_support_tooling_prune_at: std::sync::Mutex::new(None),
            last_layout_change_events_prune_at: std::sync::Mutex::new(None),
            last_oauth_token_events_prune_at: std::sync::Mutex::new(None),
        }
    }

    /// Create a scheduler with a custom notification service and email service.
    pub fn with_notification_service(
        pool: DbPool,
        announcement_repo: AnnouncementRepository,
        notification_service: Arc<NotificationService>,
        config: SchedulerConfig,
    ) -> Self {
        let email_service = EmailService::development();
        Self {
            vote_repo: VoteRepository::new(pool.clone()),
            session_repo: SessionRepository::new(pool.clone()),
            meter_repo: MeterRepository::new(pool.clone()),
            unit_resident_repo: UnitResidentRepository::new(pool.clone()),
            signature_request_repo: SignatureRequestRepository::new(pool.clone()),
            e_signature_nonce_repo: ESignatureNonceRepository::new(pool.clone()),
            financial_repo: FinancialRepository::new(pool.clone()),
            report_schedule_repo: ReportScheduleRepository::new(pool.clone()),
            platform_admin_repo: PlatformAdminRepository::new(pool.clone()),
            layout_repo: LayoutRepository::new(),
            oauth_token_event_repo: OAuthTokenEventRepository::new(pool.clone()),
            user_repo: UserRepository::new(pool.clone()),
            lease_repo: LeaseRepository::new(pool.clone()),
            pool,
            announcement_repo,
            notification_service,
            email_service,
            automation: None,
            config,
            metrics: std::sync::Mutex::new(SchedulerMetrics::default()),
            last_support_tooling_prune_at: std::sync::Mutex::new(None),
            last_layout_change_events_prune_at: std::sync::Mutex::new(None),
            last_oauth_token_events_prune_at: std::sync::Mutex::new(None),
        }
    }

    /// Create a scheduler with a custom email service (for production use).
    pub fn with_email_service(mut self, email_service: EmailService) -> Self {
        self.email_service = email_service;
        self
    }

    /// Emit scheduler-originated automation events through `engine`.
    pub fn with_automation(mut self, engine: crate::services::AutomationEngine) -> Self {
        self.automation = Some(engine);
        self
    }

    /// Get current metrics.
    pub fn get_metrics(&self) -> SchedulerMetrics {
        let guard = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        SchedulerMetrics {
            announcements_published: guard.announcements_published,
            announcements_unpinned: guard.announcements_unpinned,
            votes_activated: guard.votes_activated,
            votes_closed: guard.votes_closed,
            vote_reminders_sent: guard.vote_reminders_sent,
            meter_reminders_sent: guard.meter_reminders_sent,
            payment_reminders_sent: guard.payment_reminders_sent,
            invoices_transitioned_to_overdue: guard.invoices_transitioned_to_overdue,
            signature_reminders_sent: guard.signature_reminders_sent,
            signature_requests_expired: guard.signature_requests_expired,
            sessions_cleaned: guard.sessions_cleaned,
            login_attempts_cleaned: guard.login_attempts_cleaned,
            report_schedules_fired: guard.report_schedules_fired,
            support_tooling_events_pruned: guard.support_tooling_events_pruned,
            layout_change_events_pruned: guard.layout_change_events_pruned,
            oauth_token_events_pruned: guard.oauth_token_events_pruned,
            accounts_anonymized: guard.accounts_anonymized,
            leases_expired: guard.leases_expired,
            errors: guard.errors,
        }
    }

    /// Build the periodic ticker that drives the scheduler loop.
    ///
    /// tokio's [`interval`] defaults to [`MissedTickBehavior::Burst`]: if a
    /// scheduled run overruns `interval_secs` (e.g. a slow maintenance pass
    /// under load), every tick that elapsed in the meantime is then delivered
    /// back-to-back with no delay, so the loop fires a backlog of runs in a
    /// burst — amplifying the overload it was already struggling with. We
    /// instead [`MissedTickBehavior::Skip`] the backlog: at most one tick fires
    /// per overrun and the loop resumes on its normal cadence.
    fn build_ticker(interval_secs: u64) -> tokio::time::Interval {
        let mut ticker = interval(Duration::from_secs(interval_secs));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        ticker
    }

    /// Supervised-worker name passed to
    /// [`services::spawn_background_worker`](crate::services::spawn_background_worker)
    /// and asserted by the per-worker supervision regression test (#4189).
    pub const WORKER_NAME: &'static str = "api-server.scheduler-tick";

    /// Start the scheduler background loop under panic supervision.
    ///
    /// Routed through [`services::spawn_background_worker`](crate::services::spawn_background_worker)
    /// rather than a bare `tokio::spawn`, so a panic inside a tick is caught,
    /// logged + counted (`supervised_worker_panics_total`) and the loop
    /// restarted instead of silently killing the scheduler for the rest of the
    /// process (#4189, follow-up to #4016). The scheduler is shared into the
    /// supervisor's per-attempt factory via an `Arc`, so each restart rebuilds
    /// the loop future from the same instance.
    pub fn start(self) -> tokio::task::JoinHandle<()> {
        let interval_secs = self.config.interval_secs;
        if !self.config.enabled {
            tracing::info!("Scheduler disabled, not starting background tasks");
            return tokio::spawn(async {});
        }

        tracing::info!(
            "Starting background scheduler with {}s interval",
            self.config.interval_secs
        );

        let scheduler = Arc::new(self);
        crate::services::spawn_background_worker(Self::WORKER_NAME, move || {
            let scheduler = Arc::clone(&scheduler);
            async move {
                let mut ticker = Self::build_ticker(scheduler.config.interval_secs);
                loop {
                    ticker.tick().await;
                    scheduler.run_scheduled_tasks().await;
                }
            }
            .instrument(tracing::info_span!(
                "bg.scheduler_tick",
                interval_secs = interval_secs,
            ))
        })
    }

    /// Run all scheduled tasks.
    ///
    /// Every job is dispatched through [`Self::run_job`], which supervises it:
    /// a returned error is logged + counted, and a panic is caught at the job
    /// boundary (logged with the job identity, counted) instead of unwinding and
    /// aborting the [`Self::start`] tick loop. One misbehaving job can therefore
    /// no longer silently stop every subsequent scheduled run — the remaining
    /// jobs in this tick still run, and the next tick still fires.
    async fn run_scheduled_tasks(&self) {
        // Story 106.1: Publish scheduled announcements (state flip only).
        self.run_job(
            "publish_scheduled_announcements",
            self.publish_scheduled_announcements(),
        )
        .await;

        // Issue #2612: dispatch pending published-announcement notifications
        // (decoupled from publishing so a transient failure retries next tick).
        self.run_job(
            "dispatch_announcement_notifications",
            self.dispatch_announcement_notifications(),
        )
        .await;

        // Story 6.4 (issue #972.7): Auto-unpin announcements pinned too long
        self.run_job(
            "auto_unpin_expired_announcements",
            self.auto_unpin_expired_announcements(),
        )
        .await;

        // Story 106.2: Activate scheduled votes (state flip only).
        self.run_job("activate_scheduled_votes", self.activate_scheduled_votes())
            .await;

        // Issue #2612: dispatch pending vote-started notifications (decoupled
        // from activation so a transient failure retries next tick).
        self.run_job(
            "dispatch_vote_started_notifications",
            self.dispatch_vote_started_notifications(),
        )
        .await;

        // Story 106.2: Close expired votes (state flip only).
        self.run_job("close_expired_votes", self.close_expired_votes())
            .await;

        // Issue #2612: dispatch pending closed-vote result notifications
        // (decoupled from closing so a transient failure retries next tick).
        self.run_job(
            "dispatch_vote_closed_notifications",
            self.dispatch_vote_closed_notifications(),
        )
        .await;

        // Story 106.3: Send vote reminders
        self.run_job("send_vote_reminders", self.send_vote_reminders())
            .await;

        // Story 106.4: Clean up expired sessions
        self.run_job("cleanup_sessions", self.cleanup_sessions())
            .await;

        // Issue #2531: prune aged support_tooling_events on a daily cadence.
        self.run_job(
            "prune_support_tooling_events",
            self.prune_support_tooling_events(),
        )
        .await;

        // Issue #2563: prune aged layout_change_events on a daily cadence.
        self.run_job(
            "prune_layout_change_events",
            self.prune_layout_change_events(),
        )
        .await;

        // Epic 10A (#2628): prune aged oauth_token_events on a daily cadence.
        self.run_job("prune_oauth_token_events", self.prune_oauth_token_events())
            .await;

        // Story 84.2: Expire overdue signature requests
        self.run_job(
            "expire_signature_requests",
            self.expire_signature_requests(),
        )
        .await;

        // Story 84.2: Send signature reminder emails
        self.run_job("send_signature_reminders", self.send_signature_reminders())
            .await;

        // Story 12.2: Send meter reading reminders to residents before window closes
        self.run_job("send_meter_reminders", self.send_meter_reminders())
            .await;

        // Story 11.6: Send payment due reminders
        self.run_job("send_payment_reminders", self.send_payment_reminders())
            .await;

        // Story 11.6: Transition overdue invoices and fire escalation
        self.run_job(
            "transition_overdue_invoices",
            self.transition_overdue_invoices(),
        )
        .await;

        // Issue #2303: fire due report schedules and advance next_run_at.
        self.run_job(
            "fire_due_report_schedules",
            self.fire_due_report_schedules(),
        )
        .await;

        // Gap audit R6 P1-5: erase accounts whose GDPR grace period elapsed.
        self.run_job(
            "execute_scheduled_account_deletions",
            self.execute_scheduled_account_deletions(),
        )
        .await;

        // Gap audit R6 P2-13: expire active leases past their end date.
        self.run_job("expire_ended_leases", self.expire_ended_leases())
            .await;
    }

    // ========================================================================
    // Story 106.1: Announcement Notification Triggers
    // ========================================================================

    /// Publish all scheduled announcements that are due.
    ///
    /// Issue #2612: this now ONLY flips due announcements to `published`
    /// (leaving `notified_at = NULL`). Notification dispatch is decoupled into
    /// [`Self::dispatch_announcement_notifications`], which selects
    /// `published AND notified_at IS NULL`, resolves targets, dispatches, and
    /// stamps `notified_at` only on success. Previously publish + notify shared
    /// one loop, so a transient target-resolution/dispatch failure permanently
    /// dropped the notification (the row was already committed as published and
    /// never re-selected). Decoupling lets the next tick retry.
    async fn publish_scheduled_announcements(&self) -> Result<(), sqlx::Error> {
        // Note: Scheduler runs in background without user context.
        // These operations are privileged/admin-level and don't need RLS enforcement.
        #[allow(deprecated)]
        let published = self.announcement_repo.publish_scheduled().await?;

        if !published.is_empty() {
            tracing::info!(
                "Published {} scheduled announcement(s): {:?}",
                published.len(),
                published.iter().map(|a| a.id).collect::<Vec<_>>()
            );

            // Update metrics
            {
                let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
                metrics.announcements_published += published.len() as u64;
            }
        }

        Ok(())
    }

    /// Dispatch published-announcement notifications that have not yet been sent
    /// (issue #2612 — the durability half of the decoupled publish/notify flow).
    ///
    /// Selects `published AND notified_at IS NULL`, resolves targets, dispatches,
    /// and stamps `notified_at` ONLY on success — mirroring the "stamp only after
    /// a successful run" pattern of the retention prunes and
    /// `fire_due_report_schedules`. A transient failure (target resolution OR
    /// dispatch) is logged and the row is LEFT unstamped, so the next ~60s tick
    /// retries it instead of dropping the notification fire-once.
    ///
    /// A legitimately empty audience (`Ok(vec![])` — e.g. an unpopulated
    /// building) IS stamped: there is genuinely nobody to notify, so the row is
    /// "handled" and must not retry forever. Only a target-resolution `Err` or a
    /// dispatch `Err` leaves it unstamped for retry.
    async fn dispatch_announcement_notifications(&self) -> Result<(), sqlx::Error> {
        let pending = self
            .announcement_repo
            .find_published_pending_notification()
            .await?;

        if pending.is_empty() {
            return Ok(());
        }

        tracing::info!(
            count = pending.len(),
            "Dispatching pending announcement notifications"
        );

        for announcement in &pending {
            // A query error resolving targets is NOT an empty audience — leave
            // the row unstamped so it retries rather than being silently marked
            // notified with zero recipients.
            let target_user_ids = match self.get_announcement_target_users(announcement).await {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::error!(
                        announcement_id = %announcement.id,
                        target_type = %announcement.target_type,
                        error = %e,
                        "Failed to resolve announcement notification targets; \
                         leaving notified_at NULL so the next tick retries"
                    );
                    continue;
                }
            };

            if !target_user_ids.is_empty() {
                match self
                    .notification_service
                    .notify_announcement_published(announcement, &target_user_ids)
                    .await
                {
                    Ok(sent) => {
                        tracing::info!(
                            announcement_id = %announcement.id,
                            sent_count = sent,
                            "Sent announcement notifications"
                        );
                    }
                    Err(e) => {
                        tracing::error!(
                            announcement_id = %announcement.id,
                            error = %e,
                            "Failed to send announcement notifications; \
                             leaving notified_at NULL so the next tick retries"
                        );
                        continue;
                    }
                }
            }

            // Stamp only after a successful dispatch (or a legitimately empty
            // audience). A failed stamp is logged but not fatal — the row stays
            // unstamped and the next tick re-dispatches (at worst a duplicate
            // send, never a lost one).
            match self.announcement_repo.mark_notified(announcement.id).await {
                Ok(_) => {
                    tracing::info!(
                        announcement_id = %announcement.id,
                        title = %announcement.title,
                        target_type = %announcement.target_type,
                        "Announcement notification dispatched and stamped"
                    );
                }
                Err(e) => {
                    tracing::error!(
                        announcement_id = %announcement.id,
                        error = %e,
                        "Failed to stamp announcement notified_at after dispatch; \
                         next tick may resend"
                    );
                }
            }
        }

        Ok(())
    }

    /// Auto-unpin announcements that have been pinned longer than the
    /// configured maximum age (Story 6.4 / issue #972.7).
    async fn auto_unpin_expired_announcements(&self) -> Result<(), sqlx::Error> {
        // Note: Scheduler runs in background without user context.
        // These operations are privileged/admin-level and don't need RLS enforcement.
        let max_age = chrono::Duration::days(self.config.pin_max_age_days);
        let unpinned = self.announcement_repo.auto_unpin_expired(max_age).await?;

        if !unpinned.is_empty() {
            tracing::info!(
                "Auto-unpinned {} announcement(s) pinned longer than {} day(s): {:?}",
                unpinned.len(),
                self.config.pin_max_age_days,
                unpinned
            );

            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.announcements_unpinned += unpinned.len() as u64;
        }

        Ok(())
    }

    /// Get target users for an announcement based on target_type and target_ids.
    async fn get_announcement_target_users(
        &self,
        announcement: &db::models::Announcement,
    ) -> Result<Vec<uuid::Uuid>, sqlx::Error> {
        // Parse target_ids from JSON. On a malformed payload we fall back to an
        // empty set (fail-safe — never panic in the scheduler loop) but emit a
        // warning so a broken announcement is diagnosable instead of silently
        // publishing zero notifications.
        // `roles` stores role keys (not UUIDs) and is parsed in its own arm.
        let target_ids = if announcement.target_type == "roles" {
            Vec::new()
        } else {
            parse_announcement_target_ids(
                announcement.id,
                &announcement.target_type,
                &announcement.target_ids,
            )
        };

        match announcement.target_type.as_str() {
            "all" => {
                // Get all users in the organization. `users` has no
                // `organization_id` column — membership lives in
                // `user_memberships` (migration 00128, the canonical authz
                // spine). Join through it and filter to active grants.
                let users: Vec<(uuid::Uuid,)> = sqlx::query_as(
                    r#"
                    SELECT DISTINCT u.id
                    FROM users u
                    JOIN user_memberships m ON m.user_id = u.id
                    WHERE m.organization_id = $1
                      AND m.revoked_at IS NULL
                      AND (m.expires_at IS NULL OR m.expires_at > NOW())
                      AND u.status = 'active'
                    "#,
                )
                .bind(announcement.organization_id)
                .fetch_all(&self.pool)
                .await?;

                Ok(users.into_iter().map(|(id,)| id).collect())
            }
            "building" => {
                // Get all users associated with the specified buildings.
                // Single query across all target buildings (was N+1: one
                // SELECT per building). DISTINCT collapses duplicates that
                // existed across the old per-building results.
                //
                // Cross-tenant guard: AND-scope to the announcement's own
                // organization via `buildings.organization_id` (units reach
                // org only through buildings — see migration 00116). Without
                // this, a `target_ids` list carrying another tenant's building
                // — e.g. if create-announcement validation is bypassed — would
                // fan the notification out to that tenant's residents.
                if target_ids.is_empty() {
                    return Ok(Vec::new());
                }
                let users: Vec<(uuid::Uuid,)> = sqlx::query_as(
                    r#"
                    SELECT DISTINCT ur.user_id
                    FROM unit_residents ur
                    JOIN units u ON ur.unit_id = u.id
                    JOIN buildings b ON u.building_id = b.id
                    WHERE u.building_id = ANY($1)
                      AND b.organization_id = $2
                      AND ur.end_date IS NULL
                    "#,
                )
                .bind(&target_ids)
                .bind(announcement.organization_id)
                .fetch_all(&self.pool)
                .await?;
                Ok(users.into_iter().map(|(id,)| id).collect())
            }
            "units" => {
                // Get all users associated with the specified units.
                //
                // Cross-tenant guard: AND-scope to the announcement's own
                // organization by chaining unit_residents -> units ->
                // buildings and filtering `buildings.organization_id`. Without
                // it, a `target_ids` list carrying another tenant's unit would
                // leak the announcement across the tenant boundary if the
                // create-announcement validation is bypassed.
                if target_ids.is_empty() {
                    return Ok(Vec::new());
                }
                let users: Vec<(uuid::Uuid,)> = sqlx::query_as(
                    r#"
                    SELECT DISTINCT ur.user_id
                    FROM unit_residents ur
                    JOIN units u ON ur.unit_id = u.id
                    JOIN buildings b ON u.building_id = b.id
                    WHERE ur.unit_id = ANY($1)
                      AND b.organization_id = $2
                      AND ur.end_date IS NULL
                    "#,
                )
                .bind(&target_ids)
                .bind(announcement.organization_id)
                .fetch_all(&self.pool)
                .await?;

                Ok(users.into_iter().map(|(id,)| id).collect())
            }
            "roles" => {
                // Role keys (e.g. "owner", "tenant") are stored as JSON
                // strings in `target_ids` and match `user_memberships.role`
                // (the canonical authz spine, migration 00128) — the same
                // source the publish-time fan-out and the feed visibility
                // predicate use (R31.3).
                let role_keys: Vec<String> = announcement
                    .target_ids
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                if role_keys.is_empty() {
                    return Ok(Vec::new());
                }
                let users: Vec<(uuid::Uuid,)> = sqlx::query_as(
                    r#"
                    SELECT DISTINCT m.user_id
                    FROM user_memberships m
                    JOIN users u ON u.id = m.user_id
                    WHERE m.organization_id = $1
                      AND m.role = ANY($2)
                      AND m.revoked_at IS NULL
                      AND (m.expires_at IS NULL OR m.expires_at > NOW())
                      AND u.status = 'active'
                    "#,
                )
                .bind(announcement.organization_id)
                .bind(&role_keys)
                .fetch_all(&self.pool)
                .await?;

                Ok(users.into_iter().map(|(id,)| id).collect())
            }
            _ => {
                tracing::warn!(
                    target_type = %announcement.target_type,
                    "Unknown announcement target type"
                );
                Ok(Vec::new())
            }
        }
    }

    // ========================================================================
    // Story 106.4: Session Cleanup Task
    // ========================================================================

    /// Cleanup expired sessions and old login attempts.
    async fn cleanup_sessions(&self) -> Result<(), sqlx::Error> {
        // Cleanup expired refresh tokens
        let tokens_cleaned = self.session_repo.cleanup_expired_tokens().await?;

        // Cleanup old login attempts
        let attempts_cleaned = self.session_repo.cleanup_old_attempts().await?;

        if tokens_cleaned > 0 || attempts_cleaned > 0 {
            tracing::info!(
                tokens_cleaned = tokens_cleaned,
                attempts_cleaned = attempts_cleaned,
                "Session cleanup completed"
            );

            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.sessions_cleaned += tokens_cleaned;
            metrics.login_attempts_cleaned += attempts_cleaned;
        }

        Ok(())
    }

    // ========================================================================
    // Story 84.2: E-Signature Reminder & Expiry Tasks
    // ========================================================================

    /// Expire overdue signature requests (status pending/in_progress, expires_at < now).
    async fn expire_signature_requests(&self) -> Result<(), sqlx::Error> {
        let expired_count = self.signature_request_repo.expire_old_requests().await?;
        if expired_count > 0 {
            tracing::info!(
                expired_count = expired_count,
                "Expired overdue signature requests"
            );
            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.signature_requests_expired += expired_count as u64;
        }
        Ok(())
    }

    /// Send reminder emails for pending signature requests approaching expiry.
    async fn send_signature_reminders(&self) -> Result<(), sqlx::Error> {
        let cutoff =
            chrono::Utc::now() + chrono::Duration::days(self.config.signature_reminder_days_before);

        let expiring_requests = self
            .signature_request_repo
            .find_expiring_in_window(cutoff)
            .await?;

        if expiring_requests.is_empty() {
            return Ok(());
        }

        tracing::info!(
            count = expiring_requests.len(),
            reminder_window_days = self.config.signature_reminder_days_before,
            "Processing signature requests approaching expiry for reminders"
        );

        let provider = match LightweightProvider::from_env() {
            Ok(p) => p,
            Err(e) => {
                // Refuse to mint reminder URLs when the HMAC secret is
                // missing — startup validation ensures this should never
                // fire in production.
                tracing::error!(error = %e, "Skipping signature-reminder tick — e-signature provider misconfigured");
                return Ok(());
            }
        };
        let _base_url =
            std::env::var("BASE_URL").unwrap_or_else(|_| "http://localhost:3000".to_string());

        // Per-signer minimum interval between reminders. The scheduler ticks
        // every 60s by default; without this gate every pending signer
        // would get spammed on every tick for the entire reminder window.
        let now = chrono::Utc::now();
        let min_interval = chrono::Duration::hours(SIGNATURE_REMINDER_MIN_INTERVAL_HOURS);

        let mut total_reminders = 0u64;

        for sig_req in &expiring_requests {
            let pending_signers: Vec<_> = sig_req
                .signers
                .iter()
                .filter(|s| !s.is_complete())
                .filter(|s| {
                    // Skip signers reminded within the dedup window.
                    s.last_reminder_at
                        .map(|t| now.signed_duration_since(t) >= min_interval)
                        .unwrap_or(true)
                })
                .collect();

            if pending_signers.is_empty() {
                continue;
            }

            let expires_str = sig_req.expires_at.map(|e| e.format("%Y-%m-%d").to_string());
            let doc_label = sig_req
                .subject
                .clone()
                .unwrap_or_else(|| "Document".to_string());

            let org_id_str = sig_req.organization_id.to_string();
            for signer in pending_signers {
                let signer_status = signer.status.to_string();
                let sign_url = match provider.build_signing_url(
                    &signer.email,
                    &sig_req.id.to_string(),
                    &org_id_str,
                    &signer_status,
                ) {
                    Ok(s) => {
                        // Persist the freshly-issued nonce so the future
                        // /sign consumer can reject a replay (issue #673).
                        if let Err(e) = self
                            .e_signature_nonce_repo
                            .record_nonce(sig_req.id, s.nonce)
                            .await
                        {
                            tracing::error!(
                                error = %e,
                                signature_request_id = %sig_req.id,
                                signer_email = %signer.email,
                                "Failed to persist e-signature nonce — skipping reminder for this signer"
                            );
                            continue;
                        }
                        s.url
                    }
                    Err(e) => {
                        tracing::error!(
                            error = %e,
                            signature_request_id = %sig_req.id,
                            signer_email = %signer.email,
                            "Failed to build signing URL — skipping reminder for this signer"
                        );
                        continue;
                    }
                };

                match self
                    .email_service
                    .send_signature_reminder_email(
                        &signer.email,
                        &signer.name,
                        &doc_label,
                        &sign_url,
                        expires_str.as_deref(),
                    )
                    .await
                {
                    Ok(()) => {
                        tracing::info!(
                            signature_request_id = %sig_req.id,
                            signer_email = %signer.email,
                            "Sent scheduled signature reminder email"
                        );
                        total_reminders += 1;
                        // Stamp the signer so subsequent ticks within the
                        // dedup window skip them. Failure here is logged
                        // but not fatal — the next tick will re-evaluate.
                        if let Err(e) = self
                            .signature_request_repo
                            .touch_signer_reminder(sig_req.id, &signer.email, now)
                            .await
                        {
                            tracing::warn!(
                                error = %e,
                                signature_request_id = %sig_req.id,
                                signer_email = %signer.email,
                                "Failed to stamp last_reminder_at — next tick may resend"
                            );
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            signature_request_id = %sig_req.id,
                            signer_email = %signer.email,
                            "Failed to send scheduled signature reminder email"
                        );
                    }
                }
            }
        }

        if total_reminders > 0 {
            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.signature_reminders_sent += total_reminders;
        }

        Ok(())
    }

    // ========================================================================
    // Story 12.2: Meter Reading Reminders
    // ========================================================================

    /// Notify residents of unit-linked meters whose building has a submission
    /// window closing soon (within `meter_reminder_days_before`).
    ///
    /// Each resident receives at most ONE reminder per window per tick — the
    /// per-window `notified` set dedupes a resident who sits on several meters in
    /// the same building (#1777).
    ///
    /// Cross-tick dedup (R19.2): once a window's reminders have gone out it is
    /// stamped via `mark_window_reminder_sent` (persistent
    /// `reading_submission_windows.last_reminder_at`), and
    /// `find_windows_closing_soon` skips stamped windows, so each window is
    /// reminded once instead of every ~5 minutes until it closes. A window
    /// whose every lookup/send failed is left unstamped and retried next tick.
    ///
    /// Known limitation (#1772 finding-2): this does NOT yet skip residents who
    /// have *already submitted* a reading for the window.
    async fn send_meter_reminders(&self) -> Result<(), sqlx::Error> {
        let windows = self
            .meter_repo
            .find_windows_closing_soon(self.config.meter_reminder_days_before)
            .await?;

        if windows.is_empty() {
            return Ok(());
        }

        tracing::info!(
            count = windows.len(),
            reminder_window_days = self.config.meter_reminder_days_before,
            "Processing meter submission windows approaching close for reminders"
        );

        let mut total_reminders = 0u64;

        for window in &windows {
            // Fetch active unit meters for the building.
            let meters_page = match self
                .meter_repo
                .list_meters_for_building(window.building_id, 500, 0)
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    tracing::error!(
                        building_id = %window.building_id,
                        error = %e,
                        "Failed to list meters for building — skipping window"
                    );
                    continue;
                }
            };

            let due_date = window
                .submission_end
                .and_hms_opt(23, 59, 59)
                .map(|ndt| {
                    chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(ndt, chrono::Utc)
                })
                .unwrap_or_else(chrono::Utc::now);

            // Dedup per window (#1777): a resident on multiple unit-linked meters
            // in the same building window must receive ONE reading reminder, not
            // one per meter.
            let mut notified = std::collections::HashSet::new();
            let mut sent_for_window = 0u64;
            let mut had_failure = false;

            for meter in meters_page.meters.iter().filter(|m| m.unit_id.is_some()) {
                let unit_id = match meter.unit_id {
                    Some(id) => id,
                    None => continue,
                };

                let residents = match self.unit_resident_repo.find_by_unit(unit_id).await {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::error!(
                            unit_id = %unit_id,
                            error = %e,
                            "Failed to fetch residents for unit — skipping"
                        );
                        had_failure = true;
                        continue;
                    }
                };

                for resident in &residents {
                    // Skip residents already reminded for an earlier meter in
                    // this window (#1777).
                    if !notified.insert(resident.user_id) {
                        continue;
                    }
                    match self
                        .notification_service
                        .notify_meter_reading_due(
                            resident.user_id,
                            meter.id,
                            &meter.meter_number,
                            due_date,
                        )
                        .await
                    {
                        Ok(()) => {
                            total_reminders += 1;
                            sent_for_window += 1;
                            tracing::info!(
                                meter_id = %meter.id,
                                user_id = %resident.user_id,
                                "Sent meter reading due notification"
                            );
                        }
                        Err(e) => {
                            tracing::warn!(
                                meter_id = %meter.id,
                                user_id = %resident.user_id,
                                error = %e,
                                "Failed to send meter reading due notification"
                            );
                            had_failure = true;
                        }
                    }
                }
            }

            // Persistent dedup (R19.2): stamp the window once anything went out
            // (or there was simply nobody to remind), so later ticks skip it.
            // A window where everything failed stays unstamped and retries.
            if sent_for_window > 0 || !had_failure {
                if let Err(e) = self.meter_repo.mark_window_reminder_sent(window.id).await {
                    tracing::warn!(
                        window_id = %window.id,
                        error = %e,
                        "Failed to stamp reading window last_reminder_at — next tick may resend"
                    );
                }
            }
        }

        if total_reminders > 0 {
            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.meter_reminders_sent += total_reminders;
        }

        Ok(())
    }

    // ========================================================================
    // Story 11.6: Payment Reminder & Overdue Transition Tasks
    // ========================================================================

    /// Send payment-due reminder notifications for all `sent` invoices whose
    /// `due_date` falls within the next `payment_reminder_days_before` days.
    /// Notifications are dispatched per-resident of the invoice's unit via
    /// the existing `notify_payment_due` path (is_overdue = false).
    async fn send_payment_reminders(&self) -> Result<(), sqlx::Error> {
        let invoices = self
            .financial_repo
            .find_invoices_due_for_reminder(self.config.payment_reminder_days_before)
            .await?;

        if invoices.is_empty() {
            return Ok(());
        }

        tracing::info!(
            count = invoices.len(),
            reminder_window_days = self.config.payment_reminder_days_before,
            "Processing invoices approaching due date for payment reminders"
        );

        let mut total_sent = 0u64;

        for invoice in &invoices {
            // Resolve the invoice's reminder targets. A per-invoice failure
            // here must NOT abort the whole batch: previously this used `?`,
            // so a single invoice whose resident lookup errored (e.g. a
            // transient DB error) short-circuited `send_payment_reminders`
            // and every remaining invoice silently lost its reminder. Log
            // the failure and skip just this invoice so the rest still send.
            let user_ids = match self.get_unit_resident_user_ids(invoice.unit_id).await {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::warn!(
                        invoice_id = %invoice.id,
                        unit_id = %invoice.unit_id,
                        error = %e,
                        "Failed to resolve residents for invoice — skipping; batch continues"
                    );
                    continue;
                }
            };
            if user_ids.is_empty() {
                continue;
            }

            let amount_str = invoice.balance_due.to_string();
            let due_dt = invoice
                .due_date
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| dt.and_local_timezone(chrono::Utc).single())
                .unwrap_or_else(chrono::Utc::now);

            let mut sent_for_invoice = 0u64;
            for user_id in &user_ids {
                match self
                    .notification_service
                    .notify_payment_due(*user_id, invoice.id, &amount_str, due_dt, false)
                    .await
                {
                    Ok(()) => {
                        total_sent += 1;
                        sent_for_invoice += 1;
                        tracing::info!(
                            invoice_id = %invoice.id,
                            user_id = %user_id,
                            "Sent payment reminder notification"
                        );
                    }
                    Err(e) => {
                        tracing::warn!(
                            invoice_id = %invoice.id,
                            user_id = %user_id,
                            error = %e,
                            "Failed to send payment reminder notification"
                        );
                    }
                }
            }

            // Persistent dedup (#1790): once at least one reminder for this
            // invoice has gone out, stamp it so the next ~60s tick skips it for
            // 24h instead of re-spamming the unit. A fully-failed invoice is
            // left unstamped so it is retried on the next tick.
            if sent_for_invoice > 0 {
                if let Err(e) = self
                    .financial_repo
                    .mark_payment_reminder_sent(invoice.id)
                    .await
                {
                    tracing::warn!(
                        invoice_id = %invoice.id,
                        error = %e,
                        "Failed to stamp last_payment_reminder_at — next tick may resend"
                    );
                }
            }
        }

        if total_sent > 0 {
            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.payment_reminders_sent += total_sent;
        }

        Ok(())
    }

    /// Transition `sent`/`partial` invoices past the grace period to `overdue`
    /// and fire escalation notifications for each affected invoice.
    ///
    /// R19.3: the status flip atomically enqueues an escalation outbox row
    /// (`reminder_logs`), and the notification fan-out runs in
    /// [`Self::dispatch_overdue_escalations`] on every tick. A failed resident
    /// lookup or an all-failed send leaves the row pending so the next tick
    /// retries, instead of the escalation being lost behind an
    /// already-committed state change.
    async fn transition_overdue_invoices(&self) -> Result<(), sqlx::Error> {
        let transitioned = self
            .financial_repo
            .transition_invoices_to_overdue(self.config.overdue_grace_period_days)
            .await?;

        if !transitioned.is_empty() {
            tracing::info!(
                count = transitioned.len(),
                grace_period_days = self.config.overdue_grace_period_days,
                "Transitioned invoices to overdue status"
            );

            // Gap audit 3.1: automation rules listening for overdue payments.
            if let Some(engine) = &self.automation {
                for invoice in &transitioned {
                    let days_overdue = (chrono::Utc::now().date_naive() - invoice.due_date)
                        .num_days()
                        .max(0);
                    engine.spawn_event(
                        invoice.organization_id,
                        crate::services::automation_engine::event::PAYMENT_OVERDUE,
                        serde_json::json!({
                            "payment": {
                                "id": invoice.id,
                                "invoiceNumber": invoice.invoice_number,
                                "amount": invoice.total.to_string().parse::<f64>().unwrap_or(0.0),
                                "balanceDue": invoice.balance_due.to_string(),
                                "currency": invoice.currency,
                                "dueDate": invoice.due_date,
                                "daysOverdue": days_overdue,
                            },
                            "unit": { "id": invoice.unit_id },
                        }),
                    );
                }
            }

            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.invoices_transitioned_to_overdue += transitioned.len() as u64;
        }

        self.dispatch_overdue_escalations().await
    }

    /// Deliver pending overdue-escalation notifications (R19.3 outbox).
    ///
    /// Per invoice: resolve residents and notify each. The outbox row is marked
    /// delivered when at least one resident was notified, or when the unit has
    /// no residents (nobody to notify). A resident-lookup error or an all-failed
    /// fan-out leaves it pending for the next tick; one invoice's failure never
    /// aborts the rest of the batch.
    async fn dispatch_overdue_escalations(&self) -> Result<(), sqlx::Error> {
        let pending = self
            .financial_repo
            .find_invoices_pending_overdue_escalation()
            .await?;

        if pending.is_empty() {
            return Ok(());
        }

        let mut escalations_sent = 0u64;

        for invoice in &pending {
            let user_ids = match self.get_unit_resident_user_ids(invoice.unit_id).await {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::warn!(
                        invoice_id = %invoice.id,
                        unit_id = %invoice.unit_id,
                        error = %e,
                        "Failed to resolve residents for overdue escalation — will retry next tick"
                    );
                    continue;
                }
            };

            let amount_str = invoice.balance_due.to_string();
            let due_dt = invoice
                .due_date
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| dt.and_local_timezone(chrono::Utc).single())
                .unwrap_or_else(chrono::Utc::now);

            let mut sent_for_invoice = 0u64;
            for user_id in &user_ids {
                match self
                    .notification_service
                    .notify_payment_due(*user_id, invoice.id, &amount_str, due_dt, true)
                    .await
                {
                    Ok(()) => {
                        escalations_sent += 1;
                        sent_for_invoice += 1;
                        tracing::info!(
                            invoice_id = %invoice.id,
                            user_id = %user_id,
                            "Sent overdue escalation notification"
                        );
                    }
                    Err(e) => {
                        tracing::warn!(
                            invoice_id = %invoice.id,
                            user_id = %user_id,
                            error = %e,
                            "Failed to send overdue escalation notification"
                        );
                    }
                }
            }

            if sent_for_invoice > 0 || user_ids.is_empty() {
                if let Err(e) = self
                    .financial_repo
                    .mark_overdue_escalation_delivered(invoice.id)
                    .await
                {
                    tracing::warn!(
                        invoice_id = %invoice.id,
                        error = %e,
                        "Failed to mark overdue escalation delivered — next tick may resend"
                    );
                }
            }
        }

        tracing::info!(
            escalations_sent = escalations_sent,
            "Overdue invoice escalation notifications dispatched"
        );

        Ok(())
    }

    /// Fetch the active resident `user_id`s for a given unit. Used by the
    /// payment-reminder and overdue-transition tasks to resolve notification
    /// targets without crossing tenant boundaries (invoices are scoped to a
    /// single unit within a single organization).
    async fn get_unit_resident_user_ids(
        &self,
        unit_id: uuid::Uuid,
    ) -> Result<Vec<uuid::Uuid>, sqlx::Error> {
        let rows: Vec<(uuid::Uuid,)> = sqlx::query_as(
            r#"
            SELECT DISTINCT user_id
            FROM unit_residents
            WHERE unit_id = $1
              AND end_date IS NULL
            "#,
        )
        .bind(unit_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    // ========================================================================
    // Issue #2303: Report Schedule Due-Work Consumer
    // ========================================================================

    /// Fire report schedules that are due and advance their `next_run_at`
    /// (issue #2303, finding 1 — the previously-missing due-work consumer).
    ///
    /// Before this, `report_schedules.next_run_at` was write-only: `create` and
    /// `update_schedule` set it but nothing ever selected schedules by it, so
    /// scheduled reports never fired. This mirrors the workflow
    /// (`list_due_schedules` + `update_schedule_after_run`) and automation
    /// (`get_due_rules` + `update_next_run`) loops:
    ///
    /// 1. select active schedules whose `next_run_at` has elapsed,
    /// 2. record a `pending` execution for each so the fire is observable in the
    ///    Story 81.2 execution-history endpoints, then
    /// 3. advance `last_run_at`/`next_run_at` using the schedule's canonical
    ///    cadence (`compute_next_run_for_schedule` — cron_expression when set,
    ///    else the legacy frequency/time columns; finding 2).
    ///
    /// Advancing is what stops a schedule whose `next_run_at` is in the past from
    /// re-firing on every 60s tick. A cadence that yields no future run parks the
    /// schedule (NULL `next_run_at`) rather than spinning.
    ///
    /// NOTE: actual report *generation* and email delivery are a downstream
    /// concern — a future generator worker consumes the `pending` executions
    /// recorded here and transitions them to completed/failed. This method owns
    /// only the select-fire-advance loop.
    ///
    /// RLS (issue #2318): both tables carry FORCE RLS, and the production
    /// api-server connects as the table owner (bound by FORCE, no BYPASSRLS —
    /// see migration 00179). Running on the bare pool therefore made this loop
    /// a silent no-op: no GUC set → `get_current_org_id()` NULL → the due-work
    /// SELECT returned 0 rows. The loop now checks out a dedicated connection,
    /// reads due work under the global-read context (SELECT-only policy leg,
    /// migration 00218), and performs each schedule's writes under that
    /// schedule's own tenant context. The context is cleared before the
    /// connection returns to the pool.
    async fn fire_due_report_schedules(&self) -> Result<(), common::errors::AppError> {
        // Dedicated connection: RLS context GUCs are session-local, so the
        // whole select-fire-advance loop must run on one connection.
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| common::errors::AppError::Database(e.to_string()))?;

        // Global-read context for the cross-org due-work SELECT.
        if let Err(e) = db::tenant_context::set_global_read_context(&mut *conn, true).await {
            // Enabling failed, so the flag may be half-set; scrub before the
            // connection returns to the pool rather than leaving it ambiguous.
            Self::release_scheduler_conn(conn).await;
            return Err(common::errors::AppError::Database(e.to_string()));
        }

        let due = self
            .report_schedule_repo
            .get_due_schedules(&mut *conn)
            .await;

        // Drop the global-read flag before ANY further work — including before
        // propagating a failed SELECT. This clear must never be skipped by an
        // early `?`: if `set_global_read_context(conn, false)` itself errors, a
        // plain `?` would hand the connection back to the pool with
        // `app.global_read` still ON, and the next borrower that never sets its
        // own tenant context could then read cross-org rows through the
        // SELECT-only global-read policy leg (migration 00218). Mirror the
        // `RlsConnection::release()` guard pattern: on any teardown failure,
        // route the connection through `release_scheduler_conn` (best-effort
        // clear, else detach) so the flag can never ride back into the pool.
        if let Err(e) = db::tenant_context::set_global_read_context(&mut *conn, false).await {
            Self::release_scheduler_conn(conn).await;
            return Err(common::errors::AppError::Database(e.to_string()));
        }

        let due = match due {
            Ok(due) => due,
            Err(e) => {
                Self::release_scheduler_conn(conn).await;
                return Err(e);
            }
        };
        if due.is_empty() {
            Self::release_scheduler_conn(conn).await;
            return Ok(());
        }

        tracing::info!(count = due.len(), "Firing due report schedules");

        let now = chrono::Utc::now();
        let mut fired = 0u64;

        for schedule in &due {
            // Each due row carries its organization_id: scope the connection to
            // that tenant so the org-scoped write policies pass.
            if let Err(e) =
                db::tenant_context::set_tenant_context(&mut *conn, schedule.organization_id).await
            {
                tracing::error!(
                    schedule_id = %schedule.id,
                    organization_id = %schedule.organization_id,
                    error = %e,
                    "Failed to set tenant context — leaving schedule due for retry"
                );
                continue;
            }

            // R19.4: record the fire AND advance next_run_at in ONE
            // transaction. Previously `record_execution` auto-committed before
            // `advance_after_run`, so an advance failure left the schedule due
            // and every tick inserted another duplicate pending execution.
            let mut tx = match sqlx::Acquire::begin(&mut *conn).await {
                Ok(tx) => tx,
                Err(e) => {
                    tracing::error!(
                        schedule_id = %schedule.id,
                        error = %e,
                        "Failed to begin report fire transaction — leaving schedule due for retry"
                    );
                    continue;
                }
            };

            // Record the fire in execution history (Story 81.2). If this fails,
            // skip the advance so the schedule stays due and retries next tick
            // instead of silently losing the run.
            if let Err(e) = self
                .report_schedule_repo
                .record_execution(&mut *tx, schedule.id)
                .await
            {
                tracing::error!(
                    schedule_id = %schedule.id,
                    error = %e,
                    "Failed to record report execution — leaving schedule due for retry"
                );
                let _ = tx.rollback().await;
                continue;
            }

            // Recompute the next fire from the schedule's canonical cadence.
            let next = crate::routes::reports::compute_next_run_for_schedule(schedule, now);
            if next.is_none() {
                tracing::warn!(
                    schedule_id = %schedule.id,
                    "Could not compute next_run_at — parking schedule (next_run_at set NULL)"
                );
            }

            if let Err(e) = self
                .report_schedule_repo
                .advance_after_run(&mut *tx, schedule.id, next)
                .await
            {
                tracing::error!(
                    schedule_id = %schedule.id,
                    error = %e,
                    "Failed to advance report schedule after fire — rolling back execution record"
                );
                let _ = tx.rollback().await;
                continue;
            }

            if let Err(e) = tx.commit().await {
                tracing::error!(
                    schedule_id = %schedule.id,
                    error = %e,
                    "Failed to commit report fire — leaving schedule due for retry"
                );
                continue;
            }

            fired += 1;
            tracing::info!(
                schedule_id = %schedule.id,
                organization_id = %schedule.organization_id,
                next_run_at = ?next,
                "Fired report schedule and advanced next_run_at"
            );
        }

        // Defensive: reset every RLS-relevant GUC (tenant trio + global-read)
        // before the connection goes back to the pool so neither the last
        // schedule's tenant context nor the global-read flag can bleed onto the
        // next borrower. Routed through the same guard so a failed clear detaches
        // the connection instead of pooling it dirty.
        Self::release_scheduler_conn(conn).await;

        if fired > 0 {
            let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
            metrics.report_schedules_fired += fired;
        }

        Ok(())
    }

    /// Return the scheduler's dedicated RLS connection to the pool with its
    /// session context guaranteed clear.
    ///
    /// The due-work loop runs a cross-org SELECT under `app.global_read = on`
    /// and each schedule's writes under a per-tenant context — both are
    /// session-local GUCs (migrations 00136 / 00218). If the connection is
    /// handed back to the pool with either still set, the next borrower that
    /// forgets to establish its own tenant context inherits it: `global_read`
    /// opens the SELECT-only cross-org policy leg, and a stale tenant id scopes
    /// reads to the wrong org.
    ///
    /// Mirrors [`api_core::extractors::RlsConnection::release`] + its `Drop`
    /// fallback: attempt the synchronous `clear_request_context` (which resets
    /// the tenant trio AND `app.global_read`), and if that fails, DETACH the
    /// connection so a session whose state we could not reset is closed rather
    /// than returned to the pool where it could serve cross-org rows.
    async fn release_scheduler_conn(mut conn: sqlx::pool::PoolConnection<sqlx::Postgres>) {
        if let Err(e) = db::tenant_context::clear_request_context(&mut *conn).await {
            tracing::error!(
                error = %e,
                "SECURITY: failed to clear RLS context on scheduler connection release; \
                 detaching it so app.global_read / tenant context cannot bleed to the next borrower"
            );
            // Consume and drop (close) the connection instead of returning a
            // possibly-`global_read=on` session to the pool.
            drop(conn.detach());
        }
    }

    /// Helper to increment error count in metrics.
    fn increment_errors(&self) {
        let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        metrics.errors += 1;
    }

    /// Run one scheduled job under supervision.
    ///
    /// Each job is executed through [`run_supervised_job`], which isolates both
    /// a returned error AND a panic from the supervisor tick loop. A returned
    /// `Err` is logged (with the job identity) and counted; a panic is caught at
    /// the job boundary, logged with the job identity, counted, and — crucially
    /// — never allowed to unwind into [`Self::run_scheduled_tasks`] / the
    /// [`Self::start`] loop. Before this, an unhandled panic in any single job
    /// aborted the whole spawned task, so the scheduler stopped ticking and
    /// every subsequent scheduled run silently never fired.
    async fn run_job<F, E>(&self, job: &'static str, fut: F)
    where
        F: std::future::Future<Output = Result<(), E>>,
        E: std::fmt::Display,
    {
        match run_supervised_job(job, fut).await {
            JobOutcome::Completed => {}
            JobOutcome::Failed | JobOutcome::Panicked => self.increment_errors(),
        }
    }
}

/// Outcome of running one supervised scheduled job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobOutcome {
    /// The job ran to completion and returned `Ok(())`.
    Completed,
    /// The job returned an `Err` (logged by [`run_supervised_job`]).
    Failed,
    /// The job panicked; the panic was caught at the job boundary and logged,
    /// so the supervisor loop survives and the next tick still fires.
    Panicked,
}

/// Run a single scheduled-job future under panic supervision.
///
/// A returned `Err` is logged with the job identity and reported as
/// [`JobOutcome::Failed`]. A panic unwinding out of the job future is caught
/// here (so it can never tear down the scheduler tick loop), logged with the
/// job identity, and reported as [`JobOutcome::Panicked`]. Otherwise the job is
/// [`JobOutcome::Completed`].
async fn run_supervised_job<F, E>(job: &'static str, fut: F) -> JobOutcome
where
    F: std::future::Future<Output = Result<(), E>>,
    E: std::fmt::Display,
{
    use futures_util::FutureExt;

    // Catch a panic at the job boundary so it can never unwind into the tick
    // loop. `AssertUnwindSafe` is sound here: the scheduler holds no invariants
    // across jobs that a half-completed, panicking job could corrupt — each job
    // operates on its own pooled connection (dropped on unwind) and the only
    // shared state is the `errors`/metrics mutex, which is already recovered
    // from poisoning via `unwrap_or_else(|e| e.into_inner())`.
    match std::panic::AssertUnwindSafe(fut).catch_unwind().await {
        Ok(Ok(())) => JobOutcome::Completed,
        Ok(Err(e)) => {
            tracing::error!(job, error = %e, "scheduled job returned an error");
            JobOutcome::Failed
        }
        Err(panic) => {
            tracing::error!(
                job,
                panic = %panic_message(panic.as_ref()),
                "scheduled job panicked; caught by supervisor — tick loop continues, next tick still fires"
            );
            JobOutcome::Panicked
        }
    }
}

/// Best-effort extraction of a panic payload's message for structured logging.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = panic.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = panic.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Parse an announcement's `target_ids` JSON payload into a list of UUIDs.
///
/// Fail-safe: a malformed payload yields an empty target set (never panics in
/// the scheduler loop), but emits a `warn` carrying the announcement id and the
/// parse error so a broken announcement is diagnosable instead of silently
/// publishing zero notifications.
fn parse_announcement_target_ids(
    announcement_id: uuid::Uuid,
    target_type: &str,
    target_ids: &serde_json::Value,
) -> Vec<uuid::Uuid> {
    match serde_json::from_value(target_ids.clone()) {
        Ok(ids) => ids,
        Err(err) => {
            tracing::warn!(
                announcement_id = %announcement_id,
                target_type = %target_type,
                error = %err,
                "Failed to parse announcement target_ids; treating as empty target set"
            );
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use uuid::Uuid;

    /// Pure model of the per-window dedup performed inside
    /// [`Scheduler::send_meter_reminders`] (#1777).
    ///
    /// The live fan-out iterates a building window's unit-linked meters in
    /// order and, for each meter's unit, its residents — sending one reminder
    /// per resident per window even if that resident is on multiple meters.
    /// This helper mirrors that algorithm: walk `meters` in order, look up the
    /// residents for each meter's `unit_id`, and collect every `user_id` exactly
    /// once, preserving first-seen order. It lets the dedup decision be tested
    /// deterministically without Postgres or a live `NotificationService`.
    fn dedup_meter_reminder_targets(
        meters: &[(Uuid, Uuid)],
        residents_by_unit: &HashMap<Uuid, Vec<Uuid>>,
    ) -> Vec<Uuid> {
        let mut notified = HashSet::new();
        let mut targets = Vec::new();
        for (_meter_id, unit_id) in meters {
            let Some(residents) = residents_by_unit.get(unit_id) else {
                continue;
            };
            for &user_id in residents {
                if notified.insert(user_id) {
                    targets.push(user_id);
                }
            }
        }
        targets
    }

    #[tokio::test]
    async fn test_build_ticker_skips_missed_ticks_instead_of_bursting() {
        // Regression: the scheduler loop must NOT use tokio's default
        // `MissedTickBehavior::Burst`. Under load a run can overrun
        // `interval_secs`; with Burst the loop then fires the whole backlog of
        // missed ticks back-to-back, hammering the DB exactly when it is
        // already struggling. `build_ticker` must configure `Skip` so at most
        // one tick fires per overrun.
        let ticker = Scheduler::build_ticker(60);
        assert_eq!(
            ticker.missed_tick_behavior(),
            MissedTickBehavior::Skip,
            "scheduler ticker must skip missed ticks, not burst them"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn test_build_ticker_overrun_yields_single_catchup_not_burst() {
        // Regression for #3975. The sibling test above pins the *config* flag;
        // this one pins the *runtime behaviour* on the paused tokio clock: when
        // a scheduled run overruns the interval, `build_ticker` must deliver
        // exactly ONE catch-up tick and then resume its cadence — not fire the
        // whole backlog of missed ticks back-to-back (the `Burst` default),
        // which would hammer the DB precisely when it is already overloaded.
        //
        // These assertions fail if `build_ticker` is reverted to `Burst`: under
        // Burst the second `tick()` below would ALSO be immediate (firing the
        // t=120 backlog) instead of waiting for the next aligned boundary.
        use tokio::time::Instant;

        let period = Duration::from_secs(60);
        let mut ticker = Scheduler::build_ticker(60);

        // An interval's first tick is always immediate; consume it so the
        // timeline starts aligned at t=0 (next due tick at t=60s).
        ticker.tick().await;

        // Simulate a run that overruns by 2.5 periods: the ticks due at t=60,
        // t=120 and t=180 are all "missed" while the slow job is running.
        tokio::time::sleep(period * 3 + period / 2).await; // now at t = 210s

        // First tick after the overrun: the single catch-up. It is already due,
        // so it completes WITHOUT advancing the (paused) clock.
        let mark = Instant::now();
        ticker.tick().await;
        assert_eq!(
            mark.elapsed(),
            Duration::ZERO,
            "the one catch-up tick after an overrun must fire immediately"
        );

        // The crux: under `Skip` the remaining missed ticks (t=120, t=180) are
        // dropped and the ticker waits for the next aligned boundary (t=240s),
        // i.e. 30s from t=210. Under `Burst` this tick would instead be
        // immediate (elapsed == 0), delivering the backlog as a burst.
        let mark = Instant::now();
        ticker.tick().await;
        assert_eq!(
            mark.elapsed(),
            period / 2,
            "after the single catch-up the ticker must resume its cadence \
             (wait to the next aligned boundary at t=240s), not burst the \
             remaining missed ticks"
        );
    }

    #[test]
    fn test_meter_reminder_dedup_same_unit_one_resident_one_reminder() {
        // #1777: a resident on two unit-linked meters in the same window must
        // receive exactly ONE reminder, not one per meter.
        let unit_x = Uuid::new_v4();
        let meter_a = Uuid::new_v4();
        let meter_b = Uuid::new_v4();
        let user_u = Uuid::new_v4();

        let meters = vec![(meter_a, unit_x), (meter_b, unit_x)];
        let mut residents_by_unit = HashMap::new();
        residents_by_unit.insert(unit_x, vec![user_u]);

        let targets = dedup_meter_reminder_targets(&meters, &residents_by_unit);
        assert_eq!(targets.len(), 1, "resident reminded once across two meters");
        assert_eq!(targets, vec![user_u]);
    }

    #[test]
    fn test_meter_reminder_dedup_distinct_units_not_collapsed() {
        // Cross-unit residents must NOT be collapsed: per-window scope is
        // per-resident, not global, so two units with distinct residents both
        // get reminded.
        let unit_x = Uuid::new_v4();
        let unit_y = Uuid::new_v4();
        let meter_a = Uuid::new_v4();
        let meter_b = Uuid::new_v4();
        let user_1 = Uuid::new_v4();
        let user_2 = Uuid::new_v4();

        let meters = vec![(meter_a, unit_x), (meter_b, unit_y)];
        let mut residents_by_unit = HashMap::new();
        residents_by_unit.insert(unit_x, vec![user_1]);
        residents_by_unit.insert(unit_y, vec![user_2]);

        let targets = dedup_meter_reminder_targets(&meters, &residents_by_unit);
        assert_eq!(targets.len(), 2);
        assert!(targets.contains(&user_1));
        assert!(targets.contains(&user_2));
    }

    #[test]
    fn test_meter_reminder_dedup_shared_resident_across_units() {
        // A resident occupying two units that each have a meter in the same
        // window is still reminded only once.
        let unit_x = Uuid::new_v4();
        let unit_y = Uuid::new_v4();
        let meter_a = Uuid::new_v4();
        let meter_b = Uuid::new_v4();
        let shared_user = Uuid::new_v4();

        let meters = vec![(meter_a, unit_x), (meter_b, unit_y)];
        let mut residents_by_unit = HashMap::new();
        residents_by_unit.insert(unit_x, vec![shared_user]);
        residents_by_unit.insert(unit_y, vec![shared_user]);

        let targets = dedup_meter_reminder_targets(&meters, &residents_by_unit);
        assert_eq!(
            targets.len(),
            1,
            "same resident across two units reminded once"
        );
        assert_eq!(targets, vec![shared_user]);
    }

    /// Pure model of the org-scoped fan-out performed by the `"building"` and
    /// `"units"` legs of [`Scheduler::get_announcement_target_users`].
    ///
    /// Each candidate resident row (`user_id`, `building_org_id`) is the join
    /// `unit_residents -> units -> buildings` matched by the announcement's
    /// `target_ids`. The live SQL now carries `AND b.organization_id = $2`;
    /// this helper mirrors exactly that predicate so the cross-tenant guard is
    /// testable without Postgres. Removing the `row_org != announcement_org`
    /// skip below is equivalent to dropping the `AND b.organization_id = $2`
    /// scope from the query — which is what the regression tests assert must
    /// never leak. Order is first-seen; duplicates collapse (mirrors DISTINCT).
    fn org_scoped_target_users(
        announcement_org: Uuid,
        candidate_rows: &[(Uuid, Uuid)],
    ) -> Vec<Uuid> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for &(user_id, row_org) in candidate_rows {
            // AND b.organization_id = $2 — drop rows from any other tenant.
            if row_org != announcement_org {
                continue;
            }
            if seen.insert(user_id) {
                out.push(user_id);
            }
        }
        out
    }

    #[test]
    fn test_announcement_fanout_excludes_cross_tenant_targets() {
        // Cross-tenant leak guard: an announcement in org A whose target_ids
        // resolve (e.g. via bypassed create-time validation) to a unit/building
        // in org B must NOT fan out to org B's residents. Without the
        // `AND b.organization_id = $2` scope this test fails because
        // `cross_tenant_user` would be included.
        let org_a = Uuid::new_v4();
        let org_b = Uuid::new_v4();
        let same_tenant_user = Uuid::new_v4();
        let cross_tenant_user = Uuid::new_v4();

        let candidate_rows = vec![
            (same_tenant_user, org_a),  // resident in a building of org A
            (cross_tenant_user, org_b), // resident in a building of org B
        ];

        let targets = org_scoped_target_users(org_a, &candidate_rows);

        assert!(
            targets.contains(&same_tenant_user),
            "same-tenant resident must still be notified"
        );
        assert!(
            !targets.contains(&cross_tenant_user),
            "cross-tenant resident must NOT be notified — fan-out leaked across orgs"
        );
        assert_eq!(targets, vec![same_tenant_user]);
    }

    #[test]
    fn test_announcement_fanout_all_targets_same_org() {
        // Sanity: when every candidate belongs to the announcement's org, all
        // residents are returned (deduped, first-seen order preserved).
        let org_a = Uuid::new_v4();
        let user_1 = Uuid::new_v4();
        let user_2 = Uuid::new_v4();

        let candidate_rows = vec![
            (user_1, org_a),
            (user_2, org_a),
            (user_1, org_a), // duplicate across two matched units — collapses
        ];

        let targets = org_scoped_target_users(org_a, &candidate_rows);
        assert_eq!(targets, vec![user_1, user_2]);
    }

    /// Pure model of the per-invoice resilience policy in
    /// [`Scheduler::send_payment_reminders`].
    ///
    /// The live loop resolves each due invoice's resident targets and then
    /// sends one reminder per resident. A single invoice whose target
    /// resolution *fails* must be logged and skipped so the remaining
    /// invoices still get processed — it must NEVER abort the whole batch.
    /// Before the fix the resolution used `?`, which short-circuited the
    /// entire function on the first failing invoice (one bad reminder
    /// stopped all remaining reminders). This helper mirrors the fixed
    /// policy: walk invoices in order and skip any whose resolution errored
    /// (`Err`) or yielded no residents (`Ok(empty)`), collecting the
    /// `(invoice, resident)` pairs that WOULD be notified from the
    /// survivors. `Err(())` stands in for the `sqlx::Error` the live
    /// `get_unit_resident_user_ids` can return.
    fn resilient_payment_reminder_targets(
        resolutions: &[(Uuid, Result<Vec<Uuid>, ()>)],
    ) -> Vec<(Uuid, Uuid)> {
        let mut out = Vec::new();
        for (invoice_id, resolved) in resolutions {
            let Ok(residents) = resolved else {
                // Pre-fix this `Err` aborted the batch via `?`; post-fix it
                // is logged and skipped so later invoices still process.
                continue;
            };
            for &user in residents {
                out.push((*invoice_id, user));
            }
        }
        out
    }

    #[test]
    fn test_payment_reminder_batch_continues_past_failed_item() {
        // Regression: a single invoice whose resident resolution fails must
        // not drop the invoices that come after it. Pre-fix the `?` on
        // `get_unit_resident_user_ids` aborted `send_payment_reminders` at
        // the first failure, so `inv_c` below never got its reminder.
        let inv_a = Uuid::new_v4();
        let inv_bad = Uuid::new_v4();
        let inv_c = Uuid::new_v4();
        let user_a = Uuid::new_v4();
        let user_c = Uuid::new_v4();

        let resolutions = vec![
            (inv_a, Ok(vec![user_a])),
            (inv_bad, Err(())), // pre-fix: aborts the whole batch here
            (inv_c, Ok(vec![user_c])),
        ];

        let targets = resilient_payment_reminder_targets(&resolutions);
        assert_eq!(
            targets,
            vec![(inv_a, user_a), (inv_c, user_c)],
            "failed middle invoice must be skipped, not abort the batch"
        );
        assert!(
            targets.iter().any(|(inv, _)| *inv == inv_c),
            "invoice after the failed one must still be processed"
        );
    }

    #[test]
    fn test_payment_reminder_batch_skips_empty_but_processes_rest() {
        // An invoice with no active residents is skipped (not an error), and
        // the remaining invoices are still processed.
        let inv_empty = Uuid::new_v4();
        let inv_ok = Uuid::new_v4();
        let user_ok = Uuid::new_v4();

        let resolutions = vec![(inv_empty, Ok(vec![])), (inv_ok, Ok(vec![user_ok]))];

        let targets = resilient_payment_reminder_targets(&resolutions);
        assert_eq!(targets, vec![(inv_ok, user_ok)]);
    }

    // ------------------------------------------------------------------
    // DB-backed regression (issue #2484, follow-up to PR #2455). IG3.
    //
    // The pure-model tests above (`org_scoped_target_users`) reimplement
    // the `AND b.organization_id = $2` skip in Rust and are therefore
    // independent of the query they claim to mirror — if someone drops or
    // weakens that predicate (or the `JOIN buildings b`) in the live SQL,
    // those tests still pass. The two `#[sqlx::test]`s below exercise the
    // *real* query in `Scheduler::get_announcement_target_users` against
    // Postgres, so they fail on the pre-fix SQL and cannot be satisfied by
    // a drifted re-model. They pin both the `"building"` and `"units"`
    // legs against the cross-tenant fan-out leak the fix defends against.
    // ------------------------------------------------------------------

    async fn seed_org(pool: &sqlx::PgPool, slug: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO organizations (name, slug, contact_email, status)
            VALUES ($1, $2, $3, 'active') RETURNING id
            "#,
        )
        .bind(format!("Fanout Org {slug}"))
        .bind(format!("fanout-{slug}"))
        .bind(format!("{slug}@fanout.test"))
        .fetch_one(pool)
        .await
        .expect("seed org")
    }

    async fn seed_user(pool: &sqlx::PgPool, email: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO users (email, password_hash, name, status, email_verified_at)
            VALUES ($1, 'test_hash', 'Fanout Resident', 'active', NOW())
            RETURNING id
            "#,
        )
        .bind(email)
        .fetch_one(pool)
        .await
        .expect("seed user")
    }

    async fn seed_building(pool: &sqlx::PgPool, org_id: Uuid, slug: &str) -> Uuid {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO buildings (organization_id, street, city, postal_code, country)
            VALUES ($1, $2, 'Bratislava', '81101', 'Slovakia') RETURNING id
            "#,
        )
        .bind(org_id)
        .bind(format!("{slug} Street 1"))
        .fetch_one(pool)
        .await
        .expect("seed building")
    }

    async fn seed_unit(pool: &sqlx::PgPool, building_id: Uuid, designation: &str) -> Uuid {
        // `units` has no `organization_id` column — org is reached only via
        // the building (migration 00116), which is exactly why the fix must
        // JOIN buildings to scope the fan-out.
        sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO units (building_id, designation, floor)
            VALUES ($1, $2, 1) RETURNING id
            "#,
        )
        .bind(building_id)
        .bind(designation)
        .fetch_one(pool)
        .await
        .expect("seed unit")
    }

    async fn seed_resident(pool: &sqlx::PgPool, unit_id: Uuid, user_id: Uuid) {
        // Open-ended residency (`end_date IS NULL`) — the active-resident
        // predicate the query filters on.
        sqlx::query(
            r#"
            INSERT INTO unit_residents (unit_id, user_id, resident_type)
            VALUES ($1, $2, 'tenant')
            "#,
        )
        .bind(unit_id)
        .bind(user_id)
        .execute(pool)
        .await
        .expect("seed resident");
    }

    /// Build an in-memory published announcement owned by `org_id` and
    /// targeting `target_type` / `target_ids`. It is deliberately NOT
    /// inserted: `get_announcement_target_users` only reads the struct's
    /// fields, so no FK rows are required for the announcement itself —
    /// which lets us simulate the bypassed-create-validation path where
    /// `target_ids` carry a foreign org's building/unit.
    fn make_announcement(
        org_id: Uuid,
        target_type: &str,
        target_ids: Vec<Uuid>,
    ) -> db::models::Announcement {
        let now = chrono::Utc::now();
        db::models::Announcement {
            id: Uuid::new_v4(),
            organization_id: org_id,
            author_id: Uuid::new_v4(),
            title: "Fanout guard".to_string(),
            content: "body".to_string(),
            target_type: target_type.to_string(),
            target_ids: serde_json::json!(target_ids),
            status: "published".to_string(),
            scheduled_at: None,
            published_at: Some(now),
            pinned: false,
            pinned_at: None,
            pinned_by: None,
            comments_enabled: true,
            acknowledgment_required: false,
            created_at: now,
            updated_at: now,
        }
    }

    fn test_scheduler(pool: sqlx::PgPool) -> Scheduler {
        Scheduler::new(
            pool.clone(),
            AnnouncementRepository::new(pool),
            SchedulerConfig::default(),
        )
    }

    /// `"building"` leg: an announcement in org A whose `target_ids` include
    /// org B's building must fan out ONLY to org A's resident. Fails on the
    /// pre-fix SQL (no `JOIN buildings b` / `AND b.organization_id = $2`),
    /// which would also return org B's resident.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_announcement_building_fanout_excludes_cross_tenant_sql(pool: sqlx::PgPool) {
        let org_a = seed_org(&pool, "bld-a").await;
        let org_b = seed_org(&pool, "bld-b").await;
        let building_a = seed_building(&pool, org_a, "A").await;
        let building_b = seed_building(&pool, org_b, "B").await;
        let unit_a = seed_unit(&pool, building_a, "A-1").await;
        let unit_b = seed_unit(&pool, building_b, "B-1").await;
        let resident_a = seed_user(&pool, "bld-a@fanout.test").await;
        let resident_b = seed_user(&pool, "bld-b@fanout.test").await;
        seed_resident(&pool, unit_a, resident_a).await;
        seed_resident(&pool, unit_b, resident_b).await;

        // org A's announcement carries org B's building id in target_ids too.
        let announcement = make_announcement(org_a, "building", vec![building_a, building_b]);

        let scheduler = test_scheduler(pool.clone());
        let targets = scheduler
            .get_announcement_target_users(&announcement)
            .await
            .expect("query announcement target users");

        assert!(
            targets.contains(&resident_a),
            "org A's own resident must be notified"
        );
        assert!(
            !targets.contains(&resident_b),
            "cross-org building resident must be excluded — fan-out leaked across \
             orgs (AND b.organization_id = $2 missing or weakened in the live SQL)"
        );
        assert_eq!(
            targets,
            vec![resident_a],
            "only the owning org's resident is targeted"
        );
    }

    /// `"units"` leg: same guard, but the foreign id in `target_ids` is a
    /// unit rather than a building. Chains `unit_residents -> units ->
    /// buildings` and must exclude org B's resident.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_announcement_units_fanout_excludes_cross_tenant_sql(pool: sqlx::PgPool) {
        let org_a = seed_org(&pool, "unit-a").await;
        let org_b = seed_org(&pool, "unit-b").await;
        let building_a = seed_building(&pool, org_a, "UA").await;
        let building_b = seed_building(&pool, org_b, "UB").await;
        let unit_a = seed_unit(&pool, building_a, "UA-1").await;
        let unit_b = seed_unit(&pool, building_b, "UB-1").await;
        let resident_a = seed_user(&pool, "unit-a@fanout.test").await;
        let resident_b = seed_user(&pool, "unit-b@fanout.test").await;
        seed_resident(&pool, unit_a, resident_a).await;
        seed_resident(&pool, unit_b, resident_b).await;

        // org A's announcement carries org B's unit id in target_ids too.
        let announcement = make_announcement(org_a, "units", vec![unit_a, unit_b]);

        let scheduler = test_scheduler(pool.clone());
        let targets = scheduler
            .get_announcement_target_users(&announcement)
            .await
            .expect("query announcement target users");

        assert!(
            targets.contains(&resident_a),
            "org A's own resident must be notified"
        );
        assert!(
            !targets.contains(&resident_b),
            "cross-org unit resident must be excluded — fan-out leaked across orgs"
        );
        assert_eq!(
            targets,
            vec![resident_a],
            "only the owning org's resident is targeted"
        );
    }

    /// Seed an ACTIVE membership grant on the canonical authz spine
    /// (`user_memberships`, migration 00128). Deliberately does NOT insert a
    /// legacy `organization_members` row — the `"roles"` leg must resolve
    /// recipients from this table alone (the regression the test below pins).
    async fn seed_membership(pool: &sqlx::PgPool, org_id: Uuid, user_id: Uuid, role: &str) {
        sqlx::query(
            r#"
            INSERT INTO user_memberships (user_id, organization_id, role)
            VALUES ($1, $2, $3)
            "#,
        )
        .bind(user_id)
        .bind(org_id)
        .bind(role)
        .execute(pool)
        .await
        .expect("seed membership");
    }

    /// `"roles"` leg: role keys live in `target_ids` as JSON strings and
    /// resolve against `user_memberships.role` — the canonical authz spine
    /// (migration 00128), NOT the legacy `organization_members` table the
    /// `"all"`/`"building"`/`"units"` legs were already migrated off.
    ///
    /// Anchors three properties the fix must keep (and that the pre-fix SQL,
    /// which read `organization_members`, would have broken):
    ///   1. A resident whose active grant exists ONLY in `user_memberships`
    ///      IS targeted — the pre-fix legacy-table query would have MISSED
    ///      them (silent under-delivery). None of these users get an
    ///      `organization_members` row.
    ///   2. A same-org member with a DIFFERENT role is excluded.
    ///   3. A cross-tenant member with the targeted role is excluded, and a
    ///      revoked grant is excluded (the freshness predicate).
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_announcement_roles_fanout_resolves_from_user_memberships(pool: sqlx::PgPool) {
        let org_a = seed_org(&pool, "roles-a").await;
        let org_b = seed_org(&pool, "roles-b").await;

        // (1) owner in org A — grant lives ONLY in user_memberships.
        let owner_a = seed_user(&pool, "roles-owner-a@fanout.test").await;
        seed_membership(&pool, org_a, owner_a, "owner").await;

        // (2) wrong role in org A — must be excluded.
        let tenant_a = seed_user(&pool, "roles-tenant-a@fanout.test").await;
        seed_membership(&pool, org_a, tenant_a, "tenant").await;

        // (3a) owner in org B — cross-tenant, must be excluded.
        let owner_b = seed_user(&pool, "roles-owner-b@fanout.test").await;
        seed_membership(&pool, org_b, owner_b, "owner").await;

        // (3b) revoked owner grant in org A — stale, must be excluded.
        let revoked_a = seed_user(&pool, "roles-revoked-a@fanout.test").await;
        sqlx::query(
            r#"
            INSERT INTO user_memberships (user_id, organization_id, role, revoked_at)
            VALUES ($1, $2, 'owner', NOW())
            "#,
        )
        .bind(revoked_a)
        .bind(org_a)
        .execute(&pool)
        .await
        .expect("seed revoked membership");

        // org A announcement targeting the "owner" role.
        let mut announcement = make_announcement(org_a, "roles", Vec::new());
        announcement.target_ids = serde_json::json!(["owner"]);

        let scheduler = test_scheduler(pool.clone());
        let targets = scheduler
            .get_announcement_target_users(&announcement)
            .await
            .expect("query announcement target users");

        assert!(
            targets.contains(&owner_a),
            "org A owner whose grant lives only in user_memberships must be \
             targeted — pre-fix legacy-table SQL would have missed them"
        );
        assert!(
            !targets.contains(&tenant_a),
            "a different-role member must not be targeted by a role fan-out"
        );
        assert!(
            !targets.contains(&owner_b),
            "cross-tenant owner must be excluded — role fan-out leaked across orgs"
        );
        assert!(
            !targets.contains(&revoked_a),
            "revoked grant must be excluded — freshness predicate dropped"
        );
        assert_eq!(
            targets,
            vec![owner_a],
            "only org A's active owner is targeted"
        );
    }

    // ------------------------------------------------------------------
    // IG3 regression (issue #2612): a transient target-resolution error on the
    // announcement notification dispatch must NOT drop the notification
    // fire-once. Publishing and notifying are decoupled — publishing only flips
    // `status = 'published'` (leaving `notified_at = NULL`); a separate dispatch
    // pass resolves targets, notifies, and stamps `notified_at` ONLY on success.
    //
    // Before the fix the two shared one loop: the announcement was committed as
    // published, and a target-resolution/dispatch failure (post-#2608: logged,
    // not retried) left it published-but-never-notified with no way to re-select
    // it. This test forces a target-resolution error on the FIRST dispatch tick
    // (by transiently renaming `buildings` away, breaking the `"building"` leg's
    // JOIN) and asserts `notified_at` stays NULL — i.e. the row is NOT stamped
    // and remains eligible for retry. It then restores the table and asserts a
    // LATER tick resolves targets, dispatches, and stamps `notified_at`.
    //
    // The pre-fix code cannot satisfy this: it never had a `notified_at`
    // watermark nor a re-selecting dispatch pass, so the notification was gone
    // after the first failed tick.
    // ------------------------------------------------------------------
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_announcement_notification_retries_after_transient_error(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "retry-guard").await;
        let author = seed_user(&pool, "author@retry-guard.test").await;
        let building = seed_building(&pool, org, "RETRY").await;
        let unit = seed_unit(&pool, building, "RETRY-1").await;
        let resident = seed_user(&pool, "resident@retry-guard.test").await;
        seed_resident(&pool, unit, resident).await;

        // A scheduled, due announcement targeting the building above.
        let scheduled_at = chrono::Utc::now() - chrono::Duration::minutes(1);
        let announcement_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO announcements (
                organization_id, author_id, title, content,
                target_type, target_ids, status, scheduled_at
            )
            VALUES ($1, $2, $3, $4, 'building'::announcement_target_type, $5, 'scheduled'::announcement_status, $6)
            RETURNING id
            "#,
        )
        .bind(org)
        .bind(author)
        .bind("Retry guard")
        .bind("body")
        .bind(serde_json::json!([building]))
        .bind(scheduled_at)
        .fetch_one(&pool)
        .await
        .expect("seed scheduled announcement");

        let scheduler = test_scheduler(pool.clone());

        // Publish: flips to `published`, leaves `notified_at = NULL`.
        scheduler
            .publish_scheduled_announcements()
            .await
            .expect("publish scheduled announcements");
        let (status, notified): (String, Option<chrono::DateTime<chrono::Utc>>) =
            sqlx::query_as("SELECT status::text, notified_at FROM announcements WHERE id = $1")
                .bind(announcement_id)
                .fetch_one(&pool)
                .await
                .expect("read status/notified_at after publish");
        assert_eq!(status, "published", "publish must flip status to published");
        assert!(
            notified.is_none(),
            "publish must leave notified_at NULL (needs notification)"
        );

        // Tick 1 — sabotage ONLY target resolution: rename `buildings` away so
        // the `"building"` leg's JOIN fails. `find_published_pending_notification`
        // (announcements-only) still succeeds, so the failure is isolated to the
        // dispatch's target resolution — the transient blip the fix defends.
        sqlx::query("ALTER TABLE buildings RENAME TO buildings_hidden")
            .execute(&pool)
            .await
            .expect("rename buildings away");

        scheduler
            .dispatch_announcement_notifications()
            .await
            .expect("dispatch tolerates a per-row target-resolution error");

        let notified_after_fail: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT notified_at FROM announcements WHERE id = $1")
                .bind(announcement_id)
                .fetch_one(&pool)
                .await
                .expect("read notified_at after failed tick");
        assert!(
            notified_after_fail.is_none(),
            "a transient target-resolution error must leave notified_at NULL so the \
             announcement is retried, not dropped fire-once"
        );

        // Restore and re-tick: resolution now succeeds → dispatch → stamp.
        sqlx::query("ALTER TABLE buildings_hidden RENAME TO buildings")
            .execute(&pool)
            .await
            .expect("restore buildings");

        scheduler
            .dispatch_announcement_notifications()
            .await
            .expect("dispatch succeeds on retry");

        let notified_after_retry: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT notified_at FROM announcements WHERE id = $1")
                .bind(announcement_id)
                .fetch_one(&pool)
                .await
                .expect("read notified_at after retry");
        assert!(
            notified_after_retry.is_some(),
            "a later tick must re-attempt and stamp notified_at once dispatch succeeds"
        );
    }

    // ------------------------------------------------------------------
    // Issue #2612: a legitimately EMPTY audience (Ok(vec![]) — e.g. a target
    // building with no residents) must be stamped as notified, NOT retried
    // forever. This distinguishes "nobody to notify" (handled) from a
    // target-resolution error (retry), which the dispatch pass treats
    // differently.
    // ------------------------------------------------------------------
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_announcement_notification_stamps_empty_audience(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "empty-aud").await;
        let author = seed_user(&pool, "author@empty-aud.test").await;
        // Building targeted but with NO residents → resolves to an empty set.
        let building = seed_building(&pool, org, "EMPTY").await;

        let scheduled_at = chrono::Utc::now() - chrono::Duration::minutes(1);
        let announcement_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO announcements (
                organization_id, author_id, title, content,
                target_type, target_ids, status, scheduled_at
            )
            VALUES ($1, $2, $3, $4, 'building'::announcement_target_type, $5, 'scheduled'::announcement_status, $6)
            RETURNING id
            "#,
        )
        .bind(org)
        .bind(author)
        .bind("Empty audience")
        .bind("body")
        .bind(serde_json::json!([building]))
        .bind(scheduled_at)
        .fetch_one(&pool)
        .await
        .expect("seed scheduled announcement");

        let scheduler = test_scheduler(pool.clone());
        scheduler
            .publish_scheduled_announcements()
            .await
            .expect("publish scheduled announcements");
        scheduler
            .dispatch_announcement_notifications()
            .await
            .expect("dispatch empty-audience announcement");

        let notified: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT notified_at FROM announcements WHERE id = $1")
                .bind(announcement_id)
                .fetch_one(&pool)
                .await
                .expect("read notified_at");
        assert!(
            notified.is_some(),
            "an announcement with a legitimately empty audience must be stamped \
             notified so it is not retried on every tick forever"
        );
    }

    // ------------------------------------------------------------------
    // IG3 regression: scheduler global-read RLS GUC must never ride back
    // into the pool, even when the global-read *teardown* itself errors.
    //
    // Before the fix, `fire_due_report_schedules` dropped the flag with a
    // plain `set_global_read_context(&mut *conn, false).await?`. If that
    // disable call ITSELF errored, `?` handed the connection straight back
    // to the pool with `app.global_read` still ON — so the next borrower
    // that never set its own tenant context could read cross-org rows
    // through the SELECT-only global-read policy leg (migration 00218).
    //
    // The test forces exactly that teardown failure by replacing
    // `set_global_read_context(BOOLEAN)` with a version that honours the
    // ENABLE (so the loop genuinely turns global-read on) but RAISES on the
    // DISABLE. A `max_connections(1)` pool pins connection identity, so the
    // scheduler's dedicated connection is the very one re-acquired
    // afterwards. On the fixed code the release guard's un-sabotaged
    // `clear_request_context` fallback resets the flag before the connection
    // is pooled; on the pre-fix code the flag leaks and the assertion fails.
    // ------------------------------------------------------------------
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn fire_due_report_schedules_does_not_leak_global_read_on_teardown_error(
        pool_opts: sqlx::postgres::PgPoolOptions,
        connect_opts: sqlx::postgres::PgConnectOptions,
    ) {
        // One physical connection: the scheduler's dedicated connection and the
        // one we inspect afterward are guaranteed to be the SAME backend, so a
        // leaked session GUC is observable rather than hidden by pool identity.
        let pool = pool_opts
            .max_connections(1)
            .connect_with(connect_opts)
            .await
            .expect("build size-1 pool against the test database");

        // Sabotage ONLY the disable leg: ENABLE still flips app.global_read on
        // so the due-work SELECT runs under global-read, but DISABLE raises —
        // the exact teardown failure whose old `?` leaked the flag.
        sqlx::query(
            r#"
            CREATE OR REPLACE FUNCTION set_global_read_context(p_enabled BOOLEAN)
            RETURNS void
            LANGUAGE plpgsql
            AS $fn$
            BEGIN
                IF p_enabled THEN
                    PERFORM set_config('app.global_read', 'on', FALSE);
                ELSE
                    RAISE EXCEPTION 'simulated global-read teardown failure';
                END IF;
            END;
            $fn$;
            "#,
        )
        .execute(&pool)
        .await
        .expect("install sabotaged set_global_read_context");

        let scheduler = test_scheduler(pool.clone());

        // The disable step runs before the empty-due short-circuit, so no
        // seeded schedule is required to reach the failing teardown.
        let result = scheduler.fire_due_report_schedules().await;
        assert!(
            result.is_err(),
            "a failing global-read teardown must surface as an error"
        );

        // Re-acquire the (single) pooled connection and confirm the global-read
        // flag did NOT ride back into the pool.
        let mut conn = pool.acquire().await.expect("re-acquire pooled connection");
        let leaked: bool = sqlx::query_scalar("SELECT is_global_read_context()")
            .fetch_one(&mut *conn)
            .await
            .expect("read is_global_read_context()");
        assert!(
            !leaked,
            "app.global_read leaked back into the pooled connection after a scheduler \
             teardown error — the next tenant-scoped borrower could read cross-org rows"
        );
    }

    // ------------------------------------------------------------------
    // IG3 regression (issue #2531, PR #2547): the support_tooling_events
    // retention prune must actually DELETE aged rows *through the scheduler*,
    // advance its metric, and honour the daily-cadence gate — against a real
    // database.
    //
    // The pure-function tests in the `retention` submodule
    // (`support_tooling_prune_due`) only pin the
    // in-Rust daily-gate arithmetic; like `org_scoped_target_users` they are a
    // re-model, so they still pass if the prune is un-wired from the tick loop,
    // the sanctioned `app.retention_prune` GUC path breaks, or the metric never
    // advances. That un-wired state is exactly the bug PR #2547 fixed: the
    // repository cleanup method existed but nothing invoked it, so the
    // append-only audit trail grew without bound. This `#[sqlx::test]` drives
    // the real `Scheduler::prune_support_tooling_events` against Postgres, so it
    // FAILS on the pre-fix (un-wired) code and cannot be satisfied by a drifted
    // re-model.
    //
    // support_tooling_events carries FORCE RLS (`USING is_super_admin()`,
    // migration 00165) plus an append-only immutability trigger that only
    // permits DELETE inside the sanctioned `app.retention_prune` path
    // (migration 00222). Seed INSERTs and COUNT reads therefore run on a
    // dedicated connection elevated to super-admin; the prune's SQL function
    // self-elevates transaction-locally, so it stays independent of that
    // session context.
    // ------------------------------------------------------------------

    async fn seed_support_tooling_event(
        conn: &mut sqlx::PgConnection,
        admin_user_id: Uuid,
        age_days: i64,
    ) {
        // occurred_at is stamped explicitly so the row lands on the chosen side
        // of the 730-day retention window. INSERT is unaffected by the
        // immutability trigger, which guards only UPDATE/DELETE.
        sqlx::query(
            r#"
            INSERT INTO support_tooling_events (event_kind, admin_user_id, occurred_at)
            VALUES ('support_data_viewed', $1, NOW() - ($2 || ' days')::INTERVAL)
            "#,
        )
        .bind(admin_user_id)
        .bind(age_days.to_string())
        .execute(&mut *conn)
        .await
        .expect("seed support_tooling_event");
    }

    async fn count_support_tooling_events(conn: &mut sqlx::PgConnection) -> i64 {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM support_tooling_events")
            .fetch_one(&mut *conn)
            .await
            .expect("count support_tooling_events")
    }

    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_scheduler_prunes_aged_support_tooling_events_and_gates_daily(pool: sqlx::PgPool) {
        let admin = seed_user(&pool, "support-admin@fanout.test").await;

        // A dedicated connection elevated to super-admin for all seeding and
        // reads (the table's FORCE-RLS policy hides rows from an unelevated
        // session). Session-level (`is_local = false`) so it persists for the
        // whole test on this one connection.
        let mut ctx = pool
            .acquire()
            .await
            .expect("acquire super-admin context connection");
        sqlx::query("SELECT set_config('app.is_super_admin', 'true', false)")
            .execute(&mut *ctx)
            .await
            .expect("elevate connection to super-admin for seeding/reads");

        // One row well past the 730-day retention window, one fresh row.
        seed_support_tooling_event(&mut ctx, admin, 900).await; // aged  -> pruned
        seed_support_tooling_event(&mut ctx, admin, 1).await; //   fresh -> survives
        assert_eq!(count_support_tooling_events(&mut ctx).await, 2);

        let scheduler = test_scheduler(pool.clone());

        // First tick: prune is due (never run) → deletes only the aged row.
        scheduler
            .prune_support_tooling_events()
            .await
            .expect("prune support_tooling_events");

        assert_eq!(
            count_support_tooling_events(&mut ctx).await,
            1,
            "aged support_tooling_events row past the 730-day window must be \
             pruned by the scheduler; the fresh row must survive"
        );
        assert_eq!(
            scheduler.get_metrics().support_tooling_events_pruned,
            1,
            "the prune metric must record the single aged row deleted"
        );

        // Second tick immediately after: the daily-cadence gate must skip the
        // prune, so a freshly-aged row inserted now is NOT deleted and the
        // metric does not advance. This pins the REAL method's gate against the
        // DB, distinct from the pure `support_tooling_prune_due` helper.
        seed_support_tooling_event(&mut ctx, admin, 900).await;
        scheduler
            .prune_support_tooling_events()
            .await
            .expect("second prune within the daily window is a gated no-op");

        assert_eq!(
            count_support_tooling_events(&mut ctx).await,
            2,
            "second prune within 24h must be gated: the newly-aged row survives"
        );
        assert_eq!(
            scheduler.get_metrics().support_tooling_events_pruned,
            1,
            "a gated (skipped) prune must not advance the metric"
        );
    }

    // ------------------------------------------------------------------
    // IG3 regression (issue #2612): the vote-started notification path has the
    // same fire-once shape as the announcement path — activation was committed
    // in one tick and a transient target-resolution failure dropped the
    // notification. Decoupling means activation only flips the vote to `active`
    // (leaving `started_notified_at = NULL`) and a separate dispatch pass
    // notifies + stamps only on success. This test activates a due vote, forces
    // a target-resolution error on the first dispatch tick (renaming `units`
    // away, breaking `get_vote_eligible_users`), asserts the watermark stays
    // NULL (retryable), then restores and asserts a later tick stamps it.
    // ------------------------------------------------------------------
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_vote_started_notification_retries_after_transient_error(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "vote-retry").await;
        let author = seed_user(&pool, "author@vote-retry.test").await;
        let building = seed_building(&pool, org, "VR").await;
        let unit = seed_unit(&pool, building, "VR-1").await;
        let owner = seed_user(&pool, "owner@vote-retry.test").await;
        // get_vote_eligible_users only counts `resident_type = 'owner'`.
        sqlx::query(
            "INSERT INTO unit_residents (unit_id, user_id, resident_type) VALUES ($1, $2, 'owner')",
        )
        .bind(unit)
        .bind(owner)
        .execute(&pool)
        .await
        .expect("seed owner resident");

        // A scheduled, due vote (start_at in the past, end_at in the future).
        let start_at = chrono::Utc::now() - chrono::Duration::minutes(1);
        let end_at = chrono::Utc::now() + chrono::Duration::days(1);
        let vote_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO votes (organization_id, building_id, title, end_at, start_at, status, created_by)
            VALUES ($1, $2, $3, $4, $5, 'scheduled'::vote_status, $6)
            RETURNING id
            "#,
        )
        .bind(org)
        .bind(building)
        .bind("Vote retry")
        .bind(end_at)
        .bind(start_at)
        .bind(author)
        .fetch_one(&pool)
        .await
        .expect("seed scheduled vote");

        let scheduler = test_scheduler(pool.clone());

        // Activate: flips to `active`, leaves started_notified_at NULL.
        scheduler
            .activate_scheduled_votes()
            .await
            .expect("activate scheduled votes");
        let (status, started): (String, Option<chrono::DateTime<chrono::Utc>>) =
            sqlx::query_as("SELECT status::text, started_notified_at FROM votes WHERE id = $1")
                .bind(vote_id)
                .fetch_one(&pool)
                .await
                .expect("read status/started_notified_at after activate");
        assert_eq!(status, "active", "activation must flip status to active");
        assert!(
            started.is_none(),
            "activation must leave started_notified_at NULL (needs notification)"
        );

        // Tick 1 — sabotage target resolution: rename `units` away so
        // `get_vote_eligible_users` (JOIN units) fails.
        sqlx::query("ALTER TABLE units RENAME TO units_hidden")
            .execute(&pool)
            .await
            .expect("rename units away");
        scheduler
            .dispatch_vote_started_notifications()
            .await
            .expect("dispatch tolerates a per-vote target-resolution error");
        let started_after_fail: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT started_notified_at FROM votes WHERE id = $1")
                .bind(vote_id)
                .fetch_one(&pool)
                .await
                .expect("read started_notified_at after failed tick");
        assert!(
            started_after_fail.is_none(),
            "a transient target-resolution error must leave started_notified_at NULL \
             so the vote-started notification is retried, not dropped fire-once"
        );

        // Restore and re-tick: resolution succeeds → dispatch → stamp.
        sqlx::query("ALTER TABLE units_hidden RENAME TO units")
            .execute(&pool)
            .await
            .expect("restore units");
        scheduler
            .dispatch_vote_started_notifications()
            .await
            .expect("dispatch succeeds on retry");
        let started_after_retry: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT started_notified_at FROM votes WHERE id = $1")
                .bind(vote_id)
                .fetch_one(&pool)
                .await
                .expect("read started_notified_at after retry");
        assert!(
            started_after_retry.is_some(),
            "a later tick must re-attempt and stamp started_notified_at once dispatch succeeds"
        );
    }

    #[test]
    fn test_scheduler_config_default() {
        let config = SchedulerConfig::default();
        assert_eq!(config.interval_secs, 60);
        assert!(config.enabled);
        assert_eq!(config.vote_reminder_days_before, 1);
    }

    #[test]
    fn test_scheduler_config_pin_max_age_default() {
        // Issue #972.7: pinned announcements auto-unpin after 30 days by default.
        let config = SchedulerConfig::default();
        assert_eq!(config.pin_max_age_days, 30);
    }

    #[test]
    fn test_scheduler_config_payment_reminder_defaults() {
        let config = SchedulerConfig::default();
        assert_eq!(config.payment_reminder_days_before, 7);
        // Grace period defaults to 0: transition to overdue on the due date itself.
        assert_eq!(config.overdue_grace_period_days, 0);
    }

    #[test]
    fn test_metrics_lock_recovers_from_poison() {
        // Regression: the scheduler loop runs indefinitely and locks the
        // metrics mutex on every tick. A previous `.lock().unwrap()` meant
        // a single panic while the lock was held would poison it, so every
        // subsequent tick panicked — silently killing all scheduled work.
        // The fix locks with `.unwrap_or_else(|e| e.into_inner())`, which
        // recovers the guarded value instead of propagating the poison.
        use std::sync::{Arc, Mutex};

        let metrics = Arc::new(Mutex::new(SchedulerMetrics::default()));

        // Poison the mutex: panic while holding the guard.
        let poisoner = Arc::clone(&metrics);
        let _ = std::thread::spawn(move || {
            let mut guard = poisoner.lock().unwrap_or_else(|e| e.into_inner());
            guard.errors += 1;
            panic!("intentional panic to poison the metrics mutex");
        })
        .join();

        assert!(
            metrics.is_poisoned(),
            "mutex should be poisoned after panic"
        );

        // The recovery idiom must NOT panic and must observe the value
        // written before the poisoning panic, then allow further mutation.
        let mut guard = metrics.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(guard.errors, 1, "value written before poison is preserved");
        guard.errors += 1;
        assert_eq!(guard.errors, 2, "post-poison mutation still works");
    }

    // ------------------------------------------------------------------
    // IG3 regression (code-review: api-core scheduler — panic supervision).
    //
    // The scheduler drives ~20 jobs per tick inside a single spawned task.
    // Previously each job was awaited directly, so an unhandled panic in ONE
    // job unwound out of `run_scheduled_tasks`, aborted the spawned tick-loop
    // task, and silently stopped every subsequent scheduled run. These tests
    // pin the supervisor seam (`run_supervised_job` / the `JobOutcome` it
    // returns) that now catches a per-job panic at the job boundary so the loop
    // survives and the next tick still fires.
    //
    // Pre-fix (`run_supervised_job` awaits the job directly) the panicking-job
    // test ABORTS here: the panic propagates out of `.await` and unwinds the
    // test task, so the assertion is never reached. Post-fix the panic is
    // caught, reported as `JobOutcome::Panicked`, and control returns — and a
    // subsequent job still runs to `Completed`, proving the supervisor keeps
    // going.
    // ------------------------------------------------------------------

    #[tokio::test]
    async fn supervised_job_catches_panic_and_loop_survives() {
        // A job that panics must be CAUGHT by the supervisor, not propagated.
        let outcome =
            run_supervised_job::<_, sqlx::Error>("boom", async { panic!("scheduled job blew up") })
                .await;
        assert_eq!(
            outcome,
            JobOutcome::Panicked,
            "a panicking job must be caught at the job boundary and reported as \
             Panicked — not unwind and abort the supervisor tick loop"
        );

        // The supervisor is still usable afterwards: the "next tick" still fires.
        let next = run_supervised_job::<_, sqlx::Error>("after_panic", async { Ok(()) }).await;
        assert_eq!(
            next,
            JobOutcome::Completed,
            "the supervisor keeps running and executes the next job after catching a panic"
        );
    }

    #[tokio::test]
    async fn supervised_job_reports_completed_and_failed() {
        let ok = run_supervised_job::<_, sqlx::Error>("ok", async { Ok(()) }).await;
        assert_eq!(ok, JobOutcome::Completed);

        let failed = run_supervised_job::<_, String>("failing", async {
            Err("transient failure".to_string())
        })
        .await;
        assert_eq!(
            failed,
            JobOutcome::Failed,
            "a job that returns Err must be reported as Failed (logged + counted), \
             not conflated with a panic"
        );
    }

    #[tokio::test]
    async fn run_job_counts_panic_as_error_and_returns() {
        // Drive a panicking job through the full Scheduler supervisor wrapper and
        // confirm it (a) returns control (loop survives) and (b) counts the panic
        // in the error metric, exactly like a returned error.
        // A lazily-connected pool: `Scheduler::new` only clones the handle into
        // its repos, and no job executed here touches the database, so no live
        // Postgres is required for this unit test.
        let pool = DbPool::connect_lazy("postgres://never-used:never@127.0.0.1:1/never")
            .expect("construct lazy pool");
        let scheduler = Scheduler::new(
            pool.clone(),
            AnnouncementRepository::new(pool),
            SchedulerConfig::default(),
        );

        scheduler
            .run_job::<_, sqlx::Error>("boom", async { panic!("job panic under run_job") })
            .await;

        // Reaching this line at all proves the panic did not unwind the caller.
        assert_eq!(
            scheduler.get_metrics().errors,
            1,
            "a caught panic must be counted in the error metric like a returned error"
        );

        scheduler
            .run_job::<_, sqlx::Error>("after", async { Ok(()) })
            .await;
        assert_eq!(
            scheduler.get_metrics().errors,
            1,
            "a subsequent successful job after a caught panic must not add an error"
        );
    }

    #[test]
    fn test_scheduler_metrics_default() {
        let metrics = SchedulerMetrics::default();
        assert_eq!(metrics.announcements_published, 0);
        assert_eq!(metrics.announcements_unpinned, 0);
        assert_eq!(metrics.votes_closed, 0);
        assert_eq!(metrics.payment_reminders_sent, 0);
        assert_eq!(metrics.invoices_transitioned_to_overdue, 0);
        assert_eq!(metrics.support_tooling_events_pruned, 0);
        assert_eq!(metrics.layout_change_events_pruned, 0);
        assert_eq!(metrics.errors, 0);
    }

    #[test]
    fn test_scheduler_config_support_tooling_retention_default() {
        // Issue #2531: the append-only support_tooling_events audit trail is
        // pruned after 730 days (24 months) by default, matching the SQL-layer
        // default of cleanup_old_support_tooling_events().
        let config = SchedulerConfig::default();
        assert_eq!(config.support_tooling_retention_days, 730);
    }

    #[test]
    fn test_scheduler_config_layout_change_events_retention_default() {
        // Issue #2563: the append-only layout_change_events trail is pruned
        // after 730 days (24 months) by default, matching the SQL-layer default
        // of cleanup_old_layout_change_events().
        let config = SchedulerConfig::default();
        assert_eq!(config.layout_change_events_retention_days, 730);
    }

    #[test]
    fn test_parse_target_ids_valid_uuid_array() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let payload = serde_json::json!([a, b]);
        let ids = parse_announcement_target_ids(Uuid::new_v4(), "units", &payload);
        assert_eq!(ids, vec![a, b], "well-formed UUID array parses through");
    }

    #[test]
    fn test_parse_target_ids_empty_array() {
        let payload = serde_json::json!([]);
        let ids = parse_announcement_target_ids(Uuid::new_v4(), "units", &payload);
        assert!(ids.is_empty(), "empty array yields empty target set");
    }

    #[test]
    fn test_parse_target_ids_malformed_falls_back_to_empty() {
        // A malformed payload (object where an array of UUIDs is expected) must
        // NOT panic and must degrade to an empty target set — the warn side
        // effect makes it diagnosable, which is the point of the fix.
        let payload = serde_json::json!({ "not": "a uuid array" });
        let ids = parse_announcement_target_ids(Uuid::new_v4(), "building", &payload);
        assert!(
            ids.is_empty(),
            "malformed target_ids degrades to empty, not a panic"
        );
    }

    #[test]
    fn test_parse_target_ids_non_uuid_strings_falls_back_to_empty() {
        // Array of non-UUID strings is also malformed for a Vec<Uuid>.
        let payload = serde_json::json!(["nope", "still-not-a-uuid"]);
        let ids = parse_announcement_target_ids(Uuid::new_v4(), "roles", &payload);
        assert!(ids.is_empty(), "non-UUID string array degrades to empty");
    }

    #[test]
    fn test_parse_target_ids_null_falls_back_to_empty() {
        let payload = serde_json::Value::Null;
        let ids = parse_announcement_target_ids(Uuid::new_v4(), "all", &payload);
        assert!(ids.is_empty(), "null target_ids degrades to empty");
    }

    // ------------------------------------------------------------------
    // Regression (PR #2436): the malformed-parse must NOT be silent. IG3.
    //
    // The `*_falls_back_to_empty` tests above only pin the *return value*
    // (empty Vec). That value is identical to the pre-#2436 behaviour,
    // which parsed with `serde_json::from_value(...).unwrap_or_default()`
    // and swallowed the error silently — so those tests pass on BOTH the
    // pre-fix and post-fix code and cannot guard the regression the fix
    // actually made: emitting a diagnostic `warn` so a broken announcement
    // is discoverable instead of silently publishing zero notifications.
    //
    // This test captures the tracing output and asserts a WARN event
    // carrying the diagnostic message and the announcement id. It FAILS on
    // the pre-fix silent `unwrap_or_default()` (no event emitted) and PASSES
    // on current dev — the discriminating property IG3 requires.
    // ------------------------------------------------------------------

    /// A `MakeWriter` that appends every subscriber write into a shared
    /// buffer so a `#[test]` can inspect what tracing emitted.
    #[derive(Clone)]
    struct CaptureWriter(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for CaptureWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CaptureWriter {
        type Writer = CaptureWriter;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn test_parse_target_ids_malformed_emits_diagnostic_warning() {
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(CaptureWriter(buf.clone()))
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .finish();

        let announcement_id = Uuid::new_v4();
        let payload = serde_json::json!({ "not": "a uuid array" });

        // `parse_announcement_target_ids` is synchronous, so a thread-local
        // default subscriber captures its `warn!` deterministically.
        let ids = tracing::subscriber::with_default(subscriber, || {
            parse_announcement_target_ids(announcement_id, "building", &payload)
        });

        assert!(
            ids.is_empty(),
            "malformed target_ids must still degrade to an empty target set"
        );

        let captured = String::from_utf8(buf.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .expect("captured tracing output is valid utf-8");

        assert!(
            captured.contains("Failed to parse announcement target_ids"),
            "the malformed parse must emit a diagnostic warn, not silently \
             swallow the error (pre-#2436 used unwrap_or_default()); captured: {captured:?}"
        );
        assert!(
            captured.contains("WARN"),
            "the diagnostic must be emitted at WARN level; captured: {captured:?}"
        );
        assert!(
            captured.contains(&announcement_id.to_string()),
            "the warn must carry the announcement id so the broken row is \
             diagnosable; captured: {captured:?}"
        );
    }

    // ------------------------------------------------------------------
    // Gap audit R6 P1-5 / P2-13: GDPR erasure + lease expiry jobs.
    // ------------------------------------------------------------------

    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_scheduler_anonymizes_accounts_after_grace_period(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "gdpr").await;
        let due = seed_user(&pool, "due@gdpr.test").await;
        let pending = seed_user(&pool, "pending@gdpr.test").await;
        let building = seed_building(&pool, org, "gdpr").await;
        let unit = seed_unit(&pool, building, "G1").await;
        seed_resident(&pool, unit, due).await;
        sqlx::query(
            "INSERT INTO organization_members (organization_id, user_id, status) VALUES ($1, $2, 'active')",
        )
        .bind(org)
        .bind(due)
        .execute(&pool)
        .await
        .expect("seed member");
        sqlx::query(
            "INSERT INTO refresh_tokens (user_id, token_hash, expires_at) VALUES ($1, 'gdpr-hash', NOW() + INTERVAL '1 day')",
        )
        .bind(due)
        .execute(&pool)
        .await
        .expect("seed refresh token");
        // An audit row referencing the user must not block erasure (P1-4).
        sqlx::query("INSERT INTO audit_logs (user_id, org_id, action) VALUES ($1, $2, 'login')")
            .bind(due)
            .bind(org)
            .execute(&pool)
            .await
            .expect("seed audit log");
        sqlx::query(
            "UPDATE users SET scheduled_deletion_at = NOW() - INTERVAL '1 minute' WHERE id = $1",
        )
        .bind(due)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE users SET scheduled_deletion_at = NOW() + INTERVAL '29 days' WHERE id = $1",
        )
        .bind(pending)
        .execute(&pool)
        .await
        .unwrap();

        let scheduler = test_scheduler(pool.clone());
        scheduler
            .execute_scheduled_account_deletions()
            .await
            .expect("erasure job");

        let (email, name, status, phone, sched): (
            String,
            String,
            String,
            Option<String>,
            Option<chrono::DateTime<chrono::Utc>>,
        ) = sqlx::query_as(
            "SELECT email, name, status, phone, scheduled_deletion_at FROM users WHERE id = $1",
        )
        .bind(due)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(email, format!("deleted-{due}@deleted.invalid"));
        assert_eq!(name, "Deleted user");
        assert_eq!(status, "deleted");
        assert!(phone.is_none());
        assert!(sched.is_none());

        let live_tokens: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(due)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(live_tokens, 0, "sessions must be revoked");
        let member_status: String =
            sqlx::query_scalar("SELECT status FROM organization_members WHERE user_id = $1")
                .bind(due)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(member_status, "removed");
        let open_residencies: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM unit_residents WHERE user_id = $1 AND (end_date IS NULL OR end_date > CURRENT_DATE)",
        )
        .bind(due)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(open_residencies, 0);

        // Still inside the grace period: untouched.
        let pending_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(pending)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(pending_email, "pending@gdpr.test");
        assert_eq!(scheduler.get_metrics().accounts_anonymized, 1);

        // Idempotent: a second tick finds nothing to do.
        scheduler
            .execute_scheduled_account_deletions()
            .await
            .expect("second tick");
        assert_eq!(scheduler.get_metrics().accounts_anonymized, 1);
    }

    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn test_scheduler_expires_leases_past_end_date(pool: sqlx::PgPool) {
        let org = seed_org(&pool, "lease-exp").await;
        let building = seed_building(&pool, org, "lease-exp").await;
        let unit = seed_unit(&pool, building, "L1").await;

        async fn seed_lease(
            pool: &sqlx::PgPool,
            org: Uuid,
            unit: Uuid,
            end_offset_days: i32,
        ) -> Uuid {
            sqlx::query_scalar::<_, Uuid>(
                r#"
                INSERT INTO leases (organization_id, unit_id, landlord_name, tenant_name, tenant_email,
                                    start_date, end_date, term_months, monthly_rent, security_deposit, status)
                VALUES ($1, $2, 'L', 'T', 't@lease.test', CURRENT_DATE - 365,
                        CURRENT_DATE + $3, 12, 500, 500, 'active')
                RETURNING id
                "#,
            )
            .bind(org)
            .bind(unit)
            .bind(end_offset_days)
            .fetch_one(pool)
            .await
            .expect("seed lease")
        }

        let ended = seed_lease(&pool, org, unit, -1).await;
        let ends_today = seed_lease(&pool, org, unit, 0).await;

        let scheduler = test_scheduler(pool.clone());
        scheduler.expire_ended_leases().await.expect("lease job");

        let status = |id: Uuid| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, String>("SELECT status::text FROM leases WHERE id = $1")
                    .bind(id)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };
        assert_eq!(status(ended).await, "expired");
        assert_eq!(
            status(ends_today).await,
            "active",
            "a lease is valid through its end date"
        );
        assert_eq!(scheduler.get_metrics().leases_expired, 1);
    }
}

//! Notification service for scheduled notifications (Epic 106).
//!
//! Provides a unified abstraction for sending notifications across multiple channels:
//! - Push notifications (mobile)
//! - Email notifications
//! - In-app notifications
//!
//! The service respects user notification preferences and handles deduplication.

use chrono::{DateTime, Duration, Utc};
use db::models::notification_preference::NotificationChannel as DbNotificationChannel;
use db::models::{Announcement, Locale, Vote, VoteResults};
use db::repositories::{
    GranularNotificationRepository, NotificationPreferenceRepository, UserRepository,
};
use db::DbPool;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

use common::notifications::pipeline::PushTransport;
use common::notifications::{Notification as PushNotification, NotificationCategory};

use super::email::EmailService;
use super::push::CombinedPushAdapter;

/// Notification service errors.
#[derive(Debug, Error)]
pub enum NotificationError {
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Email error: {0}")]
    Email(String),

    #[error("User not found: {0}")]
    UserNotFound(Uuid),

    #[error("Invalid notification type")]
    InvalidType,
}

/// Types of notification events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NotificationType {
    // Announcement notifications (Story 106.1)
    AnnouncementPublished,
    AnnouncementAcknowledgmentRequired,

    // Vote notifications (Story 106.2)
    VoteStarted,
    VoteEndingSoon,
    VoteClosed,
    VoteResultsAvailable,

    // Reminder notifications (Story 106.3)
    MeterReadingDue,
    PaymentDue,
    PaymentOverdue,
    VoteReminderNotVoted,

    // Session notifications (Story 106.4)
    SessionExpiringSoon,

    // Workflow automation notifications (Epic 94): emitted by the
    // `send_notification` workflow action via `NotificationServiceSink`.
    WorkflowAction,
}

impl NotificationType {
    /// Get the event type string for granular notification preferences.
    pub fn as_event_type(&self) -> &'static str {
        match self {
            NotificationType::AnnouncementPublished => "announcement.published",
            NotificationType::AnnouncementAcknowledgmentRequired => {
                "announcement.acknowledgment_required"
            }
            NotificationType::VoteStarted => "vote.started",
            NotificationType::VoteEndingSoon => "vote.ending_soon",
            NotificationType::VoteClosed => "vote.closed",
            NotificationType::VoteResultsAvailable => "vote.results_available",
            NotificationType::MeterReadingDue => "meter.reading_due",
            NotificationType::PaymentDue => "payment.due",
            NotificationType::PaymentOverdue => "payment.overdue",
            NotificationType::VoteReminderNotVoted => "vote.reminder_not_voted",
            NotificationType::SessionExpiringSoon => "session.expiring_soon",
            NotificationType::WorkflowAction => "workflow.action",
        }
    }
}

/// Notification channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationChannel {
    Push,
    Email,
    InApp,
}

/// A notification to be sent.
#[derive(Debug, Clone)]
pub struct Notification {
    pub notification_type: NotificationType,
    pub title: String,
    pub body: String,
    pub data: serde_json::Value,
    pub channels: Vec<NotificationChannel>,
}

/// Notification service configuration.
#[derive(Clone)]
pub struct NotificationServiceConfig {
    /// Whether notifications are enabled.
    pub enabled: bool,
    /// Deduplication window in seconds (default: 5 minutes).
    pub dedup_window_secs: i64,
}

impl Default for NotificationServiceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            dedup_window_secs: 300, // 5 minutes
        }
    }
}

/// Deduplication key for notifications.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DedupKey {
    user_id: Uuid,
    notification_type: NotificationType,
    entity_id: Option<Uuid>,
}

/// Entry in the deduplication cache.
struct DedupEntry {
    sent_at: DateTime<Utc>,
}

/// Atomically decide whether a notification identified by `key` should be sent,
/// recording the send stamp in the *same* critical section when it should.
///
/// Returns `true` when a send for this key already happened within the dedup
/// window and the caller must NOT send (duplicate). Returns `false` when the
/// caller should proceed.
///
/// The invariant that makes this race-free is that the stamp is written *before*
/// the function reports "proceed", so a concurrent caller for the same key
/// observes it and is deduplicated instead of producing a second delivery.
/// Evicts stale entries (older than twice the window) while it holds the map.
fn claim_send_in_cache(
    cache: &mut std::collections::HashMap<DedupKey, DedupEntry>,
    key: DedupKey,
    window_secs: i64,
    now: DateTime<Utc>,
) -> bool {
    let cutoff = now - Duration::seconds(window_secs * 2);
    cache.retain(|_, v| v.sent_at > cutoff);

    if let Some(entry) = cache.get(&key) {
        if now - entry.sent_at < Duration::seconds(window_secs) {
            return true;
        }
    }

    // Stamp the send *before* reporting "proceed" so a concurrent caller for the
    // same key is deduplicated instead of producing a second delivery. Recording
    // it only after the send (the previous flow) left a window in which two
    // callers both passed the check and both delivered.
    cache.insert(key, DedupEntry { sent_at: now });
    false
}

/// Derive the stable `(entity_type, entity_id)` grouping pair for an in-app
/// notification written to `notification_groups` / `grouped_notifications`.
///
/// The group key the DB function builds is `entity_type || '_' || entity_id`,
/// and `(user_id, group_key)` is unique — so the pair returned here is what
/// decides whether two notifications collapse into one group or each land in
/// their own.
///
/// * When the notification refers to a concrete entity (a fault, a vote, …)
///   `entity_id` is `Some(id)`: that id groups every notification about the
///   same entity together under the generic `"notification"` entity type.
/// * When there is **no** concrete entity, the notification must still group
///   deterministically. Using a fresh random id as the fallback dropped every
///   entity-less notification into its own singleton group, defeating grouping
///   entirely. Instead we key the group on the notification's *event type*
///   (with a fixed nil `entity_id`), so repeated entity-less notifications of
///   the same type collapse into a single, stable group.
fn in_app_group_key(event_type: &str, entity_id: Option<Uuid>) -> (&str, Uuid) {
    match entity_id {
        Some(id) => ("notification", id),
        // No concrete entity: key the group on the event type with a fixed nil
        // id so repeated entity-less notifications of the same type collapse
        // into one stable group instead of each getting a fresh random group.
        None => (event_type, Uuid::nil()),
    }
}

// ============================================================================
// Nil-id event-type group retention / reset semantics (#3863 aftermath)
// ============================================================================
//
// PR #3863 made entity-less in-app notifications of the same event type collapse
// into a *single* stable group whose `entity_id` is `Uuid::nil()` (see
// `in_app_group_key`). That fixed the pre-#3863 bug where each such notification
// got a random id and its own singleton group — but it also created a new,
// unbounded object: an entity-backed group rolls over naturally (a new fault or
// vote yields a new `entity_id`, hence a new group), whereas a nil-id event-type
// group has exactly one row per `(user, event_type)` and would otherwise
// accumulate for the lifetime of the account. The two definitions below pin the
// retention/reset policy and the pre/post-#3863 metrics cutoff in one place.

/// `#3863` landing instant (2026-11-27T12:25:49Z) as a Unix timestamp — the
/// cutoff that separates the two notification-group regimes for metrics.
///
/// Before the cutoff, every entity-less in-app notification was dropped into its
/// own singleton group keyed on a random `Uuid::new_v4()`, so *no* nil-id
/// event-type group could ever accumulate — pre-cutoff groups are effectively
/// one-notification rows. At/after the cutoff, entity-less notifications of the
/// same event type collapse into one stable nil-id group. Notification-group
/// metrics (average group size, unread-group counts, …) must bucket groups by
/// `created_at` relative to this cutoff via [`group_cohort`], otherwise the
/// pre-cutoff singleton deluge skews every post-cutoff aggregate.
const NOTIFICATION_GROUPING_3863_CUTOFF_UNIX: i64 = 1_795_782_349;

/// Retention window (days) for nil-id event-type groups.
///
/// Reset semantics: a nil-id event-type group whose `latest_notification_at` is
/// older than this window is **stale** and eligible for reset — its running
/// `notification_count` restarts and a fresh retention period begins. Enforcement
/// is inline on the in-app group-append path: before a nil-id group is touched,
/// [`evaluate_nil_id_group_touch`] flags a stale group and the service resets it
/// via `GranularNotificationRepository::reset_nil_id_group_window` so the group's
/// lifetime growth stays bounded. This constant plus
/// [`nil_id_group_retention_deadline`] are the single source of truth for the
/// policy, so the enforcement and the metrics path never drift apart. Entity-backed
/// groups are exempt — they are self-limiting and keep their natural lifetime.
const NIL_ID_GROUP_RETENTION_DAYS: i64 = 30;

/// Whether a notification group is an entity-less nil-id event-type group (the
/// kind #3863 made stable), as opposed to an entity-backed group.
fn is_nil_id_group(entity_id: Uuid) -> bool {
    entity_id.is_nil()
}

/// Metrics cohort of a notification group, relative to the #3863 cutoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupCohort {
    /// Created before #3863 — a legacy singleton group (random-id fallback).
    PreGrouping,
    /// Created at/after #3863 — may be a stable nil-id event-type group.
    PostGrouping,
}

/// Classify a group by its `created_at` relative to the #3863 cutoff so
/// notification-group metrics can bucket pre- vs post-grouping cohorts.
fn group_cohort(created_at: DateTime<Utc>) -> GroupCohort {
    if created_at.timestamp() < NOTIFICATION_GROUPING_3863_CUTOFF_UNIX {
        GroupCohort::PreGrouping
    } else {
        GroupCohort::PostGrouping
    }
}

/// Instant at which a nil-id event-type group last touched at `now` becomes
/// stale and eligible for reset, absent further activity (see
/// [`NIL_ID_GROUP_RETENTION_DAYS`]). A group is resettable once its
/// `latest_notification_at` precedes the deadline derived from the current time.
fn nil_id_group_retention_deadline(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::days(NIL_ID_GROUP_RETENTION_DAYS)
}

/// Whether a nil-id event-type group last touched at `latest_notification_at`
/// has gone stale by `now`: its retention deadline (last activity +
/// [`NIL_ID_GROUP_RETENTION_DAYS`]) is in the past. A stale group has its
/// running `notification_count` and retention window reset before the next
/// notification is appended, bounding the group's lifetime growth.
fn nil_id_group_is_stale(latest_notification_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    nil_id_group_retention_deadline(latest_notification_at) < now
}

/// Outcome of evaluating a nil-id event-type group when it is touched: the
/// metrics cohort, the group's real staleness horizon, and whether the group
/// has gone stale and must have its running count + retention window reset
/// before the incoming notification is appended.
///
/// Extracting this from the `send` call site is what lets the cohort/retention
/// metric and the reset decision be driven by the group's *own* history
/// (`created_at` / `latest_notification_at`) and asserted in a unit test,
/// rather than recomputed from `now` (which made the logged cohort a constant
/// and left the retention constants without a real consumer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NilIdGroupTouch {
    cohort: GroupCohort,
    retention_deadline: DateTime<Utc>,
    needs_reset: bool,
}

/// Evaluate a nil-id event-type group that is about to receive a notification.
///
/// * `created_at` — when the group was first created (drives the metrics
///   cohort: a group created before the #3863 cutoff is a legacy singleton).
/// * `latest_notification_at` — when the group was last touched (drives the
///   retention deadline and the staleness decision).
/// * `now` — the current instant.
fn evaluate_nil_id_group_touch(
    created_at: DateTime<Utc>,
    latest_notification_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> NilIdGroupTouch {
    NilIdGroupTouch {
        // Cohort reflects when the group was *created*, so pre- and
        // post-#3863 cohorts stay distinguishable (passing `now` here made
        // every logged cohort `PostGrouping`).
        cohort: group_cohort(created_at),
        // Staleness horizon is measured from the group's *last activity*, not
        // the current instant, so it describes the real reset deadline.
        retention_deadline: nil_id_group_retention_deadline(latest_notification_at),
        needs_reset: nil_id_group_is_stale(latest_notification_at, now),
    }
}

/// The `(created_at, latest_notification_at)` history to evaluate a nil-id
/// group's retention against.
///
/// A group that already exists contributes its own stored timestamps; a
/// not-yet-created group has no history and is treated as **fresh** — created
/// and last touched at `now` — so a group's first notification never trips the
/// staleness/reset path. Extracted so this "missing group is fresh" decision is
/// named and unit-testable instead of an inline `unwrap_or` in `send_to_user`.
fn nil_id_group_history(
    existing: Option<(DateTime<Utc>, DateTime<Utc>)>,
    now: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    existing.unwrap_or((now, now))
}

/// Notification service for sending notifications across channels.
pub struct NotificationService {
    pool: DbPool,
    email_service: EmailService,
    user_repo: UserRepository,
    notification_pref_repo: NotificationPreferenceRepository,
    granular_notification_repo: GranularNotificationRepository,
    config: NotificationServiceConfig,
    /// FCM/APNs delivery. Defaults to the env-configured combined adapter,
    /// which reports the channel as skipped when no provider is configured.
    push_transport: Arc<dyn PushTransport>,
    /// Deduplication cache to prevent sending duplicate notifications.
    dedup_cache: Arc<RwLock<std::collections::HashMap<DedupKey, DedupEntry>>>,
}

impl NotificationService {
    /// Create a new notification service.
    pub fn new(
        pool: DbPool,
        email_service: EmailService,
        config: NotificationServiceConfig,
    ) -> Self {
        Self {
            user_repo: UserRepository::new(pool.clone()),
            notification_pref_repo: NotificationPreferenceRepository::new(pool.clone()),
            granular_notification_repo: GranularNotificationRepository::new(pool.clone()),
            push_transport: Arc::new(CombinedPushAdapter::from_env(pool.clone())),
            pool,
            email_service,
            config,
            dedup_cache: Arc::new(RwLock::new(std::collections::HashMap::new())),
        }
    }

    /// Replace the push transport (tests, or a shared pre-built adapter).
    pub fn with_push_transport(mut self, push_transport: Arc<dyn PushTransport>) -> Self {
        self.push_transport = push_transport;
        self
    }

    /// Create a development notification service (logs instead of sending).
    pub fn development(pool: DbPool) -> Self {
        Self::new(
            pool,
            EmailService::development(),
            NotificationServiceConfig {
                enabled: false,
                ..Default::default()
            },
        )
    }

    /// Atomically claim this `(user, type, entity)` for sending.
    ///
    /// Returns `true` when a notification for this key was already sent within
    /// the dedup window (the caller MUST skip delivery). Returns `false` after
    /// recording the send stamp, so the caller may proceed and any concurrent
    /// caller for the same key is deduplicated.
    ///
    /// The check and the stamp happen under a single write lock, so the record
    /// is made *before* the send. This closes the duplicate-send race in which
    /// two callers both passed a read-only check and then both delivered because
    /// the stamp was only written after the send.
    async fn claim_for_send(
        &self,
        user_id: Uuid,
        notification_type: NotificationType,
        entity_id: Option<Uuid>,
    ) -> bool {
        let key = DedupKey {
            user_id,
            notification_type,
            entity_id,
        };

        let mut cache = self.dedup_cache.write().await;
        claim_send_in_cache(&mut cache, key, self.config.dedup_window_secs, Utc::now())
    }

    /// Check if a user has enabled a specific notification channel for an event type.
    async fn is_channel_enabled(
        &self,
        user_id: Uuid,
        event_type: &str,
        channel: NotificationChannel,
    ) -> Result<bool, NotificationError> {
        // First check granular preferences for this specific event type
        if let Some(pref) = self
            .granular_notification_repo
            .get_user_event_preference(user_id, event_type)
            .await?
        {
            return Ok(match channel {
                NotificationChannel::Push => pref.push_enabled,
                NotificationChannel::Email => pref.email_enabled,
                NotificationChannel::InApp => pref.in_app_enabled,
            });
        }

        // Fall back to channel-level preferences
        let db_channel = match channel {
            NotificationChannel::Push => DbNotificationChannel::Push,
            NotificationChannel::Email => DbNotificationChannel::Email,
            NotificationChannel::InApp => DbNotificationChannel::InApp,
        };

        // Note: NotificationService is used in background tasks without user RLS context.
        // These are system-level lookups for notification preferences.
        #[allow(deprecated)]
        if let Some(pref) = self
            .notification_pref_repo
            .get_by_user_and_channel(user_id, db_channel)
            .await?
        {
            return Ok(pref.enabled);
        }

        // Default to enabled
        Ok(true)
    }

    /// Deliver a notification on the Push channel through the configured
    /// FCM/APNs transport.
    ///
    /// Extracted from `send_to_user`'s per-channel match so the "Push dispatches
    /// through the transport — it is not a log-only no-op" contract is
    /// unit-testable with a spy transport and without a live database (see
    /// `push_channel_dispatches_through_transport`).
    ///
    /// This arm used to only log ("Push notification (integration pending)"), so
    /// scheduled events (vote started/closed, announcement published, meter and
    /// payment reminders) that requested Push never reached a device while the
    /// service still reported success. A delivery error is logged and swallowed
    /// so it does not abort the remaining channels; `PushNotConfigured` (no
    /// provider, or the user has no registered device) is an expected skip the
    /// adapter already logged.
    async fn deliver_push_channel(
        &self,
        user_id: Uuid,
        notification: &Notification,
        entity_id: Option<Uuid>,
    ) {
        let push = to_push_notification(user_id, notification, entity_id);
        match self.push_transport.send(user_id, &push).await {
            Ok(()) => {}
            Err(common::notifications::NotificationError::PushNotConfigured) => {}
            Err(e) => {
                tracing::warn!(
                    user_id = %user_id,
                    notification_type = ?notification.notification_type,
                    error = %e,
                    "Push notification not delivered"
                );
            }
        }
    }

    /// Enforce the #3863 nil-id event-type group retention policy for a nil-id
    /// group that is about to receive an in-app notification, and record its
    /// cohort metrics.
    ///
    /// Only nil-id event-type groups (entity-less, `Uuid::nil()` id) carry the
    /// unbounded-accumulation / time-based-reset semantics; entity-backed groups
    /// are self-limiting, so the caller invokes this only for the nil-id case.
    ///
    /// Reads the group's real history (if it already exists) so the cohort
    /// reflects when it was *created* and the staleness reflects when it was
    /// *last touched*, not the current instant; a not-yet-created group is
    /// treated as fresh. Logs the cohort/retention metrics and, when the group
    /// has gone stale, resets its running count + retention window before the
    /// caller appends the incoming notification, so lifetime growth stays bounded.
    ///
    /// Extracted verbatim from `send_to_user`'s in-app arm so that large method
    /// carries one line per channel instead of this ~50-line retention block.
    async fn enforce_nil_id_group_retention(
        &self,
        user_id: Uuid,
        group_entity_type: &str,
        group_entity_id: Uuid,
        event_type: &str,
        now: DateTime<Utc>,
    ) {
        // Read the group's real history (if it already exists) so the cohort
        // and staleness reflect when the group was created / last touched, not
        // the current instant. A not-yet-created group is treated as fresh.
        let existing = match self
            .granular_notification_repo
            .get_group_for_user_entity(user_id, group_entity_type, group_entity_id)
            .await
        {
            Ok(group) => group,
            Err(e) => {
                tracing::warn!(
                    user_id = %user_id,
                    error = %e,
                    "Failed to read nil-id group for retention check"
                );
                None
            }
        };
        let (created_at, latest_notification_at) = nil_id_group_history(
            existing
                .as_ref()
                .map(|g| (g.created_at, g.latest_notification_at)),
            now,
        );
        let touch = evaluate_nil_id_group_touch(created_at, latest_notification_at, now);
        tracing::info!(
            target: "notification_group_metrics",
            user_id = %user_id,
            event_type = %event_type,
            cohort = ?touch.cohort,
            retention_days = NIL_ID_GROUP_RETENTION_DAYS,
            retention_deadline = %touch.retention_deadline,
            needs_reset = touch.needs_reset,
            "nil-id event-type notification group touched"
        );
        // A stale group has gone past its retention window: reset its running
        // count + window before the append, so the group's lifetime growth
        // stays bounded.
        if touch.needs_reset {
            if let Some(group) = existing.as_ref() {
                if let Err(e) = self
                    .granular_notification_repo
                    .reset_nil_id_group_window(user_id, group.id)
                    .await
                {
                    tracing::error!(
                        user_id = %user_id,
                        error = %e,
                        "Failed to reset stale nil-id notification group"
                    );
                }
            }
        }
    }

    /// Send a notification to a single user.
    pub async fn send_to_user(
        &self,
        user_id: Uuid,
        notification: &Notification,
        entity_id: Option<Uuid>,
    ) -> Result<(), NotificationError> {
        if !self.config.enabled {
            tracing::debug!(
                user_id = %user_id,
                notification_type = ?notification.notification_type,
                "Notification skipped (disabled)"
            );
            return Ok(());
        }

        // Atomically claim this notification for sending BEFORE delivering it.
        // Claiming stamps the dedup record up front, so a concurrent caller for
        // the same (user, type, entity) is deduplicated instead of producing a
        // second delivery. A `true` return means it was already sent in-window.
        if self
            .claim_for_send(user_id, notification.notification_type, entity_id)
            .await
        {
            tracing::debug!(
                user_id = %user_id,
                notification_type = ?notification.notification_type,
                "Notification deduplicated"
            );
            return Ok(());
        }

        // Get user
        let user = self
            .user_repo
            .find_by_id(user_id)
            .await?
            .ok_or(NotificationError::UserNotFound(user_id))?;

        let event_type = notification.notification_type.as_event_type();

        // Send via each enabled channel
        for channel in &notification.channels {
            if !self
                .is_channel_enabled(user_id, event_type, *channel)
                .await?
            {
                tracing::debug!(
                    user_id = %user_id,
                    channel = ?channel,
                    event_type = %event_type,
                    "Channel disabled for user"
                );
                continue;
            }

            match channel {
                NotificationChannel::Email => {
                    let locale = match user.locale.as_str() {
                        "sk" => Locale::Slovak,
                        "cs" => Locale::Czech,
                        "de" => Locale::German,
                        _ => Locale::English,
                    };

                    if let Err(e) = self
                        .email_service
                        .send_notification_email(
                            &user.email,
                            &user.name,
                            &notification.title,
                            &notification.body,
                            &locale,
                        )
                        .await
                    {
                        tracing::error!(
                            user_id = %user_id,
                            error = %e,
                            "Failed to send email notification"
                        );
                    }
                }
                NotificationChannel::Push => {
                    self.deliver_push_channel(user_id, notification, entity_id)
                        .await;
                }
                NotificationChannel::InApp => {
                    // Create in-app notification using granular notification repository.
                    // Derive a stable grouping key so related notifications group
                    // together instead of each landing in its own group.
                    let (group_entity_type, group_entity_id) =
                        in_app_group_key(event_type, entity_id);
                    // Enforce the #3863 nil-id event-type group retention and
                    // record cohort metrics. Only nil-id event-type groups carry
                    // the unbounded-accumulation / time-based-reset semantics;
                    // entity-backed groups are self-limiting and skipped here.
                    if is_nil_id_group(group_entity_id) {
                        self.enforce_nil_id_group_retention(
                            user_id,
                            group_entity_type,
                            group_entity_id,
                            event_type,
                            Utc::now(),
                        )
                        .await;
                    }
                    if let Err(e) = self
                        .granular_notification_repo
                        .add_notification_to_group_for_user(
                            user_id,
                            group_entity_type,
                            group_entity_id,
                            &notification.title,
                            event_type,
                            &notification.title,
                            Some(&notification.body),
                            Some(notification.data.clone()),
                            None,
                            None,
                        )
                        .await
                    {
                        tracing::error!(
                            user_id = %user_id,
                            error = %e,
                            "Failed to create in-app notification"
                        );
                    }
                }
            }
        }

        // The dedup record was already stamped by `claim_for_send` above, before
        // delivery, so there is nothing to record here.
        tracing::info!(
            user_id = %user_id,
            notification_type = ?notification.notification_type,
            "Notification sent"
        );

        Ok(())
    }

    /// Send a notification to multiple users.
    pub async fn send_to_users(
        &self,
        user_ids: &[Uuid],
        notification: &Notification,
        entity_id: Option<Uuid>,
    ) -> Result<usize, NotificationError> {
        let mut sent_count = 0;

        for user_id in user_ids {
            match self.send_to_user(*user_id, notification, entity_id).await {
                Ok(()) => sent_count += 1,
                Err(e) => {
                    tracing::warn!(
                        user_id = %user_id,
                        error = %e,
                        "Failed to send notification to user"
                    );
                }
            }
        }

        Ok(sent_count)
    }

    /// Keep only the `user_ids` that are ACTIVE members of `organization_id`
    /// (R20.3). Used to stop org-scoped senders (workflow `send_notification`)
    /// from delivering to arbitrary user UUIDs platform-wide.
    ///
    /// `organization_members` has FORCE RLS with a "see only your own
    /// membership" SELECT policy, so this system-level lookup runs on a
    /// dedicated connection under an org-scoped super-admin request context,
    /// released via `clear_or_discard` so the elevated context can never be
    /// recycled into the pool. The query itself is org-keyed.
    pub async fn filter_active_org_members(
        &self,
        organization_id: Uuid,
        user_ids: &[Uuid],
    ) -> Result<Vec<Uuid>, NotificationError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut conn = self.pool.acquire().await?;
        if let Err(e) =
            db::tenant_context::set_request_context(&mut *conn, Some(organization_id), None, true)
                .await
        {
            db::tenant_context::clear_or_discard(conn, "notification.filter_active_org_members")
                .await;
            return Err(e.into());
        }

        let rows: Result<Vec<(Uuid,)>, sqlx::Error> = sqlx::query_as(
            "SELECT DISTINCT user_id FROM organization_members \
             WHERE organization_id = $1 AND user_id = ANY($2) AND status = 'active'",
        )
        .bind(organization_id)
        .bind(user_ids)
        .fetch_all(&mut *conn)
        .await;

        db::tenant_context::clear_or_discard(conn, "notification.filter_active_org_members").await;

        let members: std::collections::HashSet<Uuid> = rows?.into_iter().map(|(id,)| id).collect();
        // Preserve the caller's order (and drop duplicates).
        let mut seen = std::collections::HashSet::new();
        Ok(user_ids
            .iter()
            .copied()
            .filter(|id| members.contains(id) && seen.insert(*id))
            .collect())
    }

    // ========================================================================
    // Announcement Notifications (Story 106.1)
    // ========================================================================

    /// Send notification when an announcement is published.
    pub async fn notify_announcement_published(
        &self,
        announcement: &Announcement,
        target_user_ids: &[Uuid],
    ) -> Result<usize, NotificationError> {
        let notification = Notification {
            notification_type: if announcement.acknowledgment_required {
                NotificationType::AnnouncementAcknowledgmentRequired
            } else {
                NotificationType::AnnouncementPublished
            },
            title: format!("New Announcement: {}", announcement.title),
            body: if announcement.acknowledgment_required {
                format!(
                    "{} - Please acknowledge this announcement.",
                    truncate_text(&announcement.content, 100)
                )
            } else {
                truncate_text(&announcement.content, 150)
            },
            data: serde_json::json!({
                "announcement_id": announcement.id,
                "organization_id": announcement.organization_id,
                "acknowledgment_required": announcement.acknowledgment_required,
            }),
            channels: vec![
                NotificationChannel::InApp,
                NotificationChannel::Email,
                NotificationChannel::Push,
            ],
        };

        self.send_to_users(target_user_ids, &notification, Some(announcement.id))
            .await
    }

    // ========================================================================
    // Vote Notifications (Story 106.2)
    // ========================================================================

    /// Send notification when a vote starts.
    pub async fn notify_vote_started(
        &self,
        vote: &Vote,
        eligible_user_ids: &[Uuid],
    ) -> Result<usize, NotificationError> {
        let notification = Notification {
            notification_type: NotificationType::VoteStarted,
            title: format!("New Vote: {}", vote.title),
            body: format!(
                "A new vote has started: \"{}\". Deadline: {}",
                vote.title,
                vote.end_at.format("%Y-%m-%d %H:%M")
            ),
            data: serde_json::json!({
                "vote_id": vote.id,
                "organization_id": vote.organization_id,
                "building_id": vote.building_id,
                "end_at": vote.end_at.to_rfc3339(),
            }),
            channels: vec![
                NotificationChannel::InApp,
                NotificationChannel::Email,
                NotificationChannel::Push,
            ],
        };

        self.send_to_users(eligible_user_ids, &notification, Some(vote.id))
            .await
    }

    /// Send notification when a vote is ending soon.
    pub async fn notify_vote_ending_soon(
        &self,
        vote: &Vote,
        user_ids_not_voted: &[Uuid],
    ) -> Result<usize, NotificationError> {
        let notification = Notification {
            notification_type: NotificationType::VoteEndingSoon,
            title: format!("Vote Ending Soon: {}", vote.title),
            body: format!(
                "The vote \"{}\" ends at {}. Don't forget to cast your vote!",
                vote.title,
                vote.end_at.format("%Y-%m-%d %H:%M")
            ),
            data: serde_json::json!({
                "vote_id": vote.id,
                "end_at": vote.end_at.to_rfc3339(),
            }),
            channels: vec![NotificationChannel::InApp, NotificationChannel::Push],
        };

        self.send_to_users(user_ids_not_voted, &notification, Some(vote.id))
            .await
    }

    /// Send notification when a vote is closed with results.
    pub async fn notify_vote_closed(
        &self,
        vote: &Vote,
        results: &VoteResults,
        participant_ids: &[Uuid],
    ) -> Result<usize, NotificationError> {
        let quorum_text = if results.quorum_met {
            "Quorum was met."
        } else {
            "Quorum was not met."
        };

        let notification = Notification {
            notification_type: NotificationType::VoteClosed,
            title: format!("Vote Closed: {}", vote.title),
            body: format!(
                "The vote \"{}\" has closed. {} Participation: {:.1}%",
                vote.title, quorum_text, results.participation_rate
            ),
            data: serde_json::json!({
                "vote_id": vote.id,
                "quorum_met": results.quorum_met,
                "participation_rate": results.participation_rate,
                "participation_count": results.participation_count,
            }),
            channels: vec![NotificationChannel::InApp, NotificationChannel::Email],
        };

        self.send_to_users(participant_ids, &notification, Some(vote.id))
            .await
    }

    // ========================================================================
    // Reminder Notifications (Story 106.3)
    // ========================================================================

    /// Send meter reading reminder.
    pub async fn notify_meter_reading_due(
        &self,
        user_id: Uuid,
        meter_id: Uuid,
        meter_number: &str,
        due_date: DateTime<Utc>,
    ) -> Result<(), NotificationError> {
        let notification = Notification {
            notification_type: NotificationType::MeterReadingDue,
            title: "Meter Reading Due".to_string(),
            body: format!(
                "Please submit your meter reading for meter {} by {}.",
                meter_number,
                due_date.format("%Y-%m-%d")
            ),
            data: serde_json::json!({
                "meter_id": meter_id,
                "meter_number": meter_number,
                "due_date": due_date.to_rfc3339(),
            }),
            channels: vec![NotificationChannel::InApp, NotificationChannel::Push],
        };

        self.send_to_user(user_id, &notification, Some(meter_id))
            .await
    }

    /// Send payment due reminder.
    pub async fn notify_payment_due(
        &self,
        user_id: Uuid,
        invoice_id: Uuid,
        amount: &str,
        due_date: DateTime<Utc>,
        is_overdue: bool,
    ) -> Result<(), NotificationError> {
        let notification_type = if is_overdue {
            NotificationType::PaymentOverdue
        } else {
            NotificationType::PaymentDue
        };

        let (title, body) = if is_overdue {
            (
                "Payment Overdue".to_string(),
                format!(
                    "Your payment of {} was due on {}. Please pay immediately to avoid late fees.",
                    amount,
                    due_date.format("%Y-%m-%d")
                ),
            )
        } else {
            (
                "Payment Reminder".to_string(),
                format!(
                    "Your payment of {} is due on {}.",
                    amount,
                    due_date.format("%Y-%m-%d")
                ),
            )
        };

        let notification = Notification {
            notification_type,
            title,
            body,
            data: serde_json::json!({
                "invoice_id": invoice_id,
                "amount": amount,
                "due_date": due_date.to_rfc3339(),
                "is_overdue": is_overdue,
            }),
            channels: vec![
                NotificationChannel::InApp,
                NotificationChannel::Email,
                NotificationChannel::Push,
            ],
        };

        self.send_to_user(user_id, &notification, Some(invoice_id))
            .await
    }

    /// Send vote reminder for users who haven't voted yet.
    pub async fn notify_vote_reminder(
        &self,
        vote: &Vote,
        user_ids_not_voted: &[Uuid],
    ) -> Result<usize, NotificationError> {
        let notification = Notification {
            notification_type: NotificationType::VoteReminderNotVoted,
            title: format!("Reminder: Vote on \"{}\"", vote.title),
            body: format!(
                "You haven't voted yet on \"{}\". The vote ends {}.",
                vote.title,
                vote.end_at.format("%Y-%m-%d %H:%M")
            ),
            data: serde_json::json!({
                "vote_id": vote.id,
                "end_at": vote.end_at.to_rfc3339(),
            }),
            channels: vec![NotificationChannel::InApp, NotificationChannel::Push],
        };

        self.send_to_users(user_ids_not_voted, &notification, Some(vote.id))
            .await
    }

    // ========================================================================
    // Cleanup and Maintenance
    // ========================================================================

    /// Clear the deduplication cache.
    pub async fn clear_dedup_cache(&self) {
        let mut cache = self.dedup_cache.write().await;
        cache.clear();
    }

    /// Get the current size of the deduplication cache.
    pub async fn dedup_cache_size(&self) -> usize {
        let cache = self.dedup_cache.read().await;
        cache.len()
    }
}

/// Helper function to truncate text to a maximum length.
fn truncate_text(text: &str, max_len: usize) -> String {
    if text.len() <= max_len {
        text.to_string()
    } else {
        let mut truncated = text.chars().take(max_len - 3).collect::<String>();
        truncated.push_str("...");
        truncated
    }
}

/// Metrics for the notification service.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NotificationMetrics {
    pub total_sent: u64,
    pub email_sent: u64,
    pub push_sent: u64,
    pub in_app_sent: u64,
    pub deduplicated: u64,
    pub failed: u64,
}

/// Category the push payload is filed under, by notification type.
fn push_category(notification_type: NotificationType) -> NotificationCategory {
    match notification_type {
        NotificationType::AnnouncementPublished
        | NotificationType::AnnouncementAcknowledgmentRequired => {
            NotificationCategory::Announcements
        }
        NotificationType::VoteStarted
        | NotificationType::VoteEndingSoon
        | NotificationType::VoteClosed
        | NotificationType::VoteResultsAvailable
        | NotificationType::VoteReminderNotVoted => NotificationCategory::Votes,
        NotificationType::PaymentDue | NotificationType::PaymentOverdue => {
            NotificationCategory::Financial
        }
        NotificationType::MeterReadingDue
        | NotificationType::SessionExpiringSoon
        | NotificationType::WorkflowAction => NotificationCategory::System,
    }
}

/// Entity kind the mobile app routes a tap on (`data.type`), when the
/// notification points at one. The app maps it to a list or detail screen.
fn push_entity_type(notification_type: NotificationType) -> Option<&'static str> {
    match push_category(notification_type) {
        NotificationCategory::Announcements => Some("announcement"),
        NotificationCategory::Votes => Some("vote"),
        _ => None,
    }
}

/// Build the transport-level push payload from a service notification. The
/// event type and entity id ride along in `data`, together with the
/// `type` / `id` pair the mobile app reads to open the matching screen.
fn to_push_notification(
    user_id: Uuid,
    notification: &Notification,
    entity_id: Option<Uuid>,
) -> PushNotification {
    let mut push = PushNotification::new(
        user_id,
        push_category(notification.notification_type),
        notification.title.clone(),
        notification.body.clone(),
    );
    let mut data = match &notification.data {
        serde_json::Value::Object(map) => map.clone(),
        _ => serde_json::Map::new(),
    };
    data.insert(
        "event_type".to_string(),
        serde_json::Value::String(notification.notification_type.as_event_type().to_string()),
    );
    let entity_type = push_entity_type(notification.notification_type);
    if let Some(entity_type) = entity_type {
        data.insert(
            "type".to_string(),
            serde_json::Value::String(entity_type.to_string()),
        );
    }
    if let Some(id) = entity_id {
        data.insert(
            "entity_id".to_string(),
            serde_json::Value::String(id.to_string()),
        );
        if entity_type.is_some() {
            data.insert("id".to_string(), serde_json::Value::String(id.to_string()));
        }
    }
    push.data = Some(serde_json::Value::Object(data));
    push
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Spy push transport that records every `send` call so a test can assert
    /// the Push channel actually dispatched through it.
    #[derive(Default)]
    struct RecordingPushTransport {
        calls: Mutex<Vec<(Uuid, PushNotification)>>,
    }

    #[async_trait::async_trait]
    impl PushTransport for RecordingPushTransport {
        async fn send(
            &self,
            user_id: Uuid,
            notification: &PushNotification,
        ) -> common::notifications::TransportResult {
            self.calls
                .lock()
                .unwrap()
                .push((user_id, notification.clone()));
            Ok(())
        }
    }

    /// A lazy pool pointed at an unreachable address — `deliver_push_channel`
    /// never queries the DB, so this is never connected to.
    fn unused_pool() -> DbPool {
        sqlx::PgPool::connect_lazy("postgres://never-used:never@127.0.0.1:1/never")
            .expect("connect_lazy builds without connecting")
    }

    /// Regression (`code-review-api-core-notif-push-channel-noop`): the Push
    /// channel must DISPATCH through the configured push transport, not silently
    /// "succeed" without delivering. The arm was once a log-only no-op ("Push
    /// notification (integration pending)"), so every push a user explicitly
    /// opted into (vote reminders, payment-due, announcements) was dropped while
    /// `send_to_user` still returned `Ok(())` and logged "Notification sent".
    ///
    /// This drives the exact delegation `send_to_user`'s Push arm performs,
    /// through a spy transport and with no live database, and pins that the push
    /// payload reaches the transport with the right recipient, category and
    /// routing data — so a revert to the silent no-op fails here.
    #[tokio::test]
    async fn push_channel_dispatches_through_transport() {
        let spy = Arc::new(RecordingPushTransport::default());
        let service = NotificationService::new(
            unused_pool(),
            EmailService::development(),
            NotificationServiceConfig::default(),
        )
        .with_push_transport(spy.clone());

        let user_id = Uuid::new_v4();
        let vote_id = Uuid::new_v4();
        let notification = Notification {
            notification_type: NotificationType::VoteReminderNotVoted,
            title: "Reminder: Vote".to_string(),
            body: "Cast your vote".to_string(),
            data: serde_json::json!({ "vote_id": vote_id }),
            channels: vec![NotificationChannel::Push],
        };

        service
            .deliver_push_channel(user_id, &notification, Some(vote_id))
            .await;

        let calls = spy.calls.lock().unwrap();
        assert_eq!(
            calls.len(),
            1,
            "Push channel must dispatch exactly one push through the transport, \
             not silently drop it"
        );
        assert_eq!(calls[0].0, user_id, "push must target the intended user");
        let push = &calls[0].1;
        assert_eq!(push.title, "Reminder: Vote");
        assert_eq!(push.category, NotificationCategory::Votes);
        let data = push.data.as_ref().expect("push routing data payload");
        assert_eq!(data["event_type"], "vote.reminder_not_voted");
        assert_eq!(data["entity_id"], vote_id.to_string());
    }

    #[test]
    fn push_payload_carries_title_body_category_and_routing_data() {
        let user_id = Uuid::new_v4();
        let vote_id = Uuid::new_v4();
        let notification = Notification {
            notification_type: NotificationType::VoteStarted,
            title: "New vote".to_string(),
            body: "Roof repair".to_string(),
            data: serde_json::json!({ "vote_id": vote_id }),
            channels: vec![NotificationChannel::Push],
        };

        let push = to_push_notification(user_id, &notification, Some(vote_id));

        assert_eq!(push.user_id, user_id);
        assert_eq!(push.title, "New vote");
        assert_eq!(push.body, "Roof repair");
        assert_eq!(push.category, NotificationCategory::Votes);
        let data = push.data.expect("data payload");
        assert_eq!(data["event_type"], "vote.started");
        assert_eq!(data["entity_id"], vote_id.to_string());
        assert_eq!(data["vote_id"], vote_id.to_string());
        // The pair the mobile app reads to open the vote on tap.
        assert_eq!(data["type"], "vote");
        assert_eq!(data["id"], vote_id.to_string());
    }

    #[test]
    fn push_category_covers_every_reminder_type() {
        assert_eq!(
            push_category(NotificationType::AnnouncementPublished),
            NotificationCategory::Announcements
        );
        assert_eq!(
            push_category(NotificationType::PaymentOverdue),
            NotificationCategory::Financial
        );
        assert_eq!(
            push_category(NotificationType::VoteReminderNotVoted),
            NotificationCategory::Votes
        );
    }

    #[test]
    fn test_notification_type_event_type() {
        assert_eq!(
            NotificationType::AnnouncementPublished.as_event_type(),
            "announcement.published"
        );
        assert_eq!(NotificationType::VoteClosed.as_event_type(), "vote.closed");
        assert_eq!(
            NotificationType::MeterReadingDue.as_event_type(),
            "meter.reading_due"
        );
    }

    #[test]
    fn test_truncate_text() {
        assert_eq!(truncate_text("Hello", 10), "Hello");
        assert_eq!(truncate_text("Hello World", 10), "Hello W...");
        assert_eq!(truncate_text("Hi", 10), "Hi");
    }

    fn dedup_key() -> DedupKey {
        DedupKey {
            user_id: Uuid::new_v4(),
            notification_type: NotificationType::AnnouncementPublished,
            entity_id: Some(Uuid::new_v4()),
        }
    }

    // Regression: the send path must record the send stamp *before* delivering,
    // so two callers racing on the same (user, type, entity) result in exactly
    // one notification. Recording the stamp only after the send (the old flow)
    // let both callers pass the dedup check and double-notify.
    #[test]
    fn claim_send_dedups_concurrent_callers() {
        let mut cache = std::collections::HashMap::new();
        let key = dedup_key();
        let now = Utc::now();

        // Caller A claims the send and proceeds to deliver.
        let a_duplicate = claim_send_in_cache(&mut cache, key.clone(), 300, now);
        assert!(!a_duplicate, "first caller must be allowed to send");

        // Caller B races in before A has finished delivering: it must be
        // deduplicated, because A's claim already stamped the record.
        let b_duplicate = claim_send_in_cache(&mut cache, key, 300, now);
        assert!(
            b_duplicate,
            "second concurrent caller must be deduplicated (no duplicate send)"
        );
    }

    // A stamp older than the dedup window must not suppress a fresh send.
    #[test]
    fn claim_send_allows_after_window() {
        let mut cache = std::collections::HashMap::new();
        let key = dedup_key();
        let now = Utc::now();

        assert!(!claim_send_in_cache(&mut cache, key.clone(), 300, now));
        // 10 minutes later — well past the 5-minute window.
        let later = now + Duration::seconds(600);
        assert!(
            !claim_send_in_cache(&mut cache, key, 300, later),
            "a send past the dedup window must be allowed again"
        );
    }

    /// Regression (`code-review-api-core-notification-random-group-key`): an
    /// in-app notification with no concrete entity must still group
    /// deterministically. The grouping key used a random `Uuid::new_v4()`
    /// fallback, so every entity-less notification of the same event type for a
    /// user produced a *different* `(entity_type, entity_id)` pair — i.e. a
    /// distinct group — defeating grouping entirely.
    ///
    /// Two entity-less notifications of the same event type must therefore
    /// resolve to the same grouping key.
    #[test]
    fn in_app_group_key_is_deterministic_for_entity_less_notifications() {
        let event_type = NotificationType::SessionExpiringSoon.as_event_type();

        let first = in_app_group_key(event_type, None);
        let second = in_app_group_key(event_type, None);

        assert_eq!(
            first, second,
            "entity-less notifications of the same event type must share one \
             stable grouping key, not a random per-notification one"
        );
    }

    /// Different event types must still fall into different groups, and a
    /// concrete entity id must group by that entity (not by event type).
    #[test]
    fn in_app_group_key_separates_event_types_and_honours_entity_id() {
        let vote = in_app_group_key(NotificationType::VoteStarted.as_event_type(), None);
        let payment = in_app_group_key(NotificationType::PaymentDue.as_event_type(), None);
        assert_ne!(
            vote, payment,
            "distinct event types must not collapse into the same group"
        );

        // A concrete entity groups by that entity under the generic type.
        let entity = Uuid::new_v4();
        let with_entity =
            in_app_group_key(NotificationType::VoteStarted.as_event_type(), Some(entity));
        assert_eq!(
            with_entity,
            ("notification", entity),
            "a concrete entity id must drive the group key"
        );
        // Same entity id → same key regardless of how many times we ask.
        assert_eq!(
            with_entity,
            in_app_group_key(NotificationType::VoteStarted.as_event_type(), Some(entity))
        );
    }

    /// Only the entity-less nil-id event-type groups (the ones #3863 made
    /// stable and unbounded) carry the retention/reset semantics; entity-backed
    /// groups are self-limiting and must be excluded.
    #[test]
    fn nil_id_group_is_detected_only_for_entity_less_fallback() {
        // `in_app_group_key` returns a nil id exactly for the entity-less path.
        let (_, entity_less_id) =
            in_app_group_key(NotificationType::SessionExpiringSoon.as_event_type(), None);
        assert!(
            is_nil_id_group(entity_less_id),
            "the entity-less fallback must be classified as a nil-id group"
        );

        let (_, entity_id) = in_app_group_key(
            NotificationType::VoteStarted.as_event_type(),
            Some(Uuid::new_v4()),
        );
        assert!(
            !is_nil_id_group(entity_id),
            "an entity-backed group must not be classified as a nil-id group"
        );
    }

    /// The #3863 cutoff splits notification-group metrics into pre- and
    /// post-grouping cohorts: a group created a second before the cutoff is a
    /// legacy singleton, one created at/after it may be a stable nil-id group.
    #[test]
    fn group_cohort_splits_on_the_3863_cutoff() {
        let cutoff = DateTime::<Utc>::from_timestamp(NOTIFICATION_GROUPING_3863_CUTOFF_UNIX, 0)
            .expect("cutoff constant is a valid timestamp");

        assert_eq!(
            group_cohort(cutoff - Duration::seconds(1)),
            GroupCohort::PreGrouping,
            "a group created before the cutoff is a legacy singleton cohort"
        );
        assert_eq!(
            group_cohort(cutoff),
            GroupCohort::PostGrouping,
            "a group created exactly at the cutoff is in the post-grouping cohort"
        );
        assert_eq!(
            group_cohort(cutoff + Duration::seconds(1)),
            GroupCohort::PostGrouping,
            "a group created after the cutoff is in the post-grouping cohort"
        );
    }

    /// A nil-id group's reset deadline is exactly `NIL_ID_GROUP_RETENTION_DAYS`
    /// after its last activity — the point past which it is stale and resettable.
    #[test]
    fn nil_id_group_retention_deadline_is_the_configured_window() {
        let now = DateTime::<Utc>::from_timestamp(NOTIFICATION_GROUPING_3863_CUTOFF_UNIX, 0)
            .expect("cutoff constant is a valid timestamp");

        assert_eq!(
            nil_id_group_retention_deadline(now),
            now + Duration::days(NIL_ID_GROUP_RETENTION_DAYS),
            "the retention deadline must be the configured window past last activity"
        );
        // A group idle for just over the window has passed its deadline (stale);
        // one idle for just under it has not.
        let stale_latest = now - Duration::days(NIL_ID_GROUP_RETENTION_DAYS) - Duration::seconds(1);
        let fresh_latest = now - Duration::days(NIL_ID_GROUP_RETENTION_DAYS) + Duration::seconds(1);
        assert!(
            nil_id_group_retention_deadline(stale_latest) < now,
            "a group idle longer than the retention window is past its reset deadline"
        );
        assert!(
            nil_id_group_retention_deadline(fresh_latest) > now,
            "a group idle for less than the retention window is not yet resettable"
        );
    }

    /// Characterization (issue #3909, verify pass): the staleness boundary is
    /// *exclusive*. A nil-id group last touched **exactly**
    /// `NIL_ID_GROUP_RETENTION_DAYS` before `now` is NOT yet stale — only a group
    /// idle strictly longer than the window is reset. This pins the `<` (not
    /// `<=`) comparator in [`nil_id_group_is_stale`] and the `needs_reset` it
    /// feeds via [`evaluate_nil_id_group_touch`]: a refactor flipping the
    /// comparator would silently change retention semantics (resetting a group a
    /// full day early) and escape every other test, which probe the deadline
    /// helper with ±1s offsets or use `RETENTION_DAYS + 1` rather than the exact
    /// edge.
    #[test]
    fn nil_id_group_staleness_boundary_is_exclusive() {
        let now = DateTime::<Utc>::from_timestamp(NOTIFICATION_GROUPING_3863_CUTOFF_UNIX, 0)
            .expect("cutoff constant is a valid timestamp");

        // Last touched exactly one window ago: deadline == now, and `< now` is
        // false, so the group is on the edge but NOT stale.
        let at_boundary = now - Duration::days(NIL_ID_GROUP_RETENTION_DAYS);
        assert_eq!(
            nil_id_group_retention_deadline(at_boundary),
            now,
            "a group idle for exactly the window has its deadline land on now"
        );
        assert!(
            !nil_id_group_is_stale(at_boundary, now),
            "the staleness boundary is exclusive: idle for exactly the window is \
             not yet stale (pins `<`, not `<=`)"
        );

        // One second past the window: strictly over the deadline, so stale.
        let past_boundary = at_boundary - Duration::seconds(1);
        assert!(
            nil_id_group_is_stale(past_boundary, now),
            "a group idle strictly longer than the window is stale"
        );

        // The same edge propagates through the touch evaluation into `needs_reset`
        // — the field that actually gates the reset write at the call site.
        let created_at = now - Duration::days(1);
        assert!(
            !evaluate_nil_id_group_touch(created_at, at_boundary, now).needs_reset,
            "a group touched exactly one window ago must not be flagged for reset"
        );
        assert!(
            evaluate_nil_id_group_touch(created_at, past_boundary, now).needs_reset,
            "a group touched just over one window ago must be flagged for reset"
        );
    }

    /// A not-yet-created nil-id group has no stored history, so its retention
    /// evaluation must treat it as fresh (created and last touched at `now`) —
    /// otherwise a group's very first notification could be misclassified as a
    /// stale, pre-cutoff group and wrongly reset. An existing group contributes
    /// its own stored timestamps unchanged.
    #[test]
    fn nil_id_group_history_treats_missing_group_as_fresh() {
        let now = DateTime::<Utc>::from_timestamp(NOTIFICATION_GROUPING_3863_CUTOFF_UNIX, 0)
            .expect("cutoff constant is a valid timestamp");

        // Missing group → fresh: both timestamps are `now`, so a touch evaluated
        // from this history is PostGrouping and never flags a reset.
        assert_eq!(nil_id_group_history(None, now), (now, now));
        let fresh = evaluate_nil_id_group_touch(now, now, now);
        assert_eq!(fresh.cohort, GroupCohort::PostGrouping);
        assert!(
            !fresh.needs_reset,
            "a brand-new nil-id group must never be flagged stale on first touch"
        );

        // Existing group → its own stored timestamps, passed through verbatim.
        let created_at = now - Duration::days(400);
        let latest_notification_at = now - Duration::days(1);
        assert_eq!(
            nil_id_group_history(Some((created_at, latest_notification_at)), now),
            (created_at, latest_notification_at),
            "an existing group must keep its own created/last-touched timestamps"
        );
    }

    /// IG3 regression (issue #3909): when a nil-id event-type group is touched,
    /// the evaluation that feeds the metrics log + reset path must be driven by
    /// the group's own history — `created_at` for the cohort, and
    /// `latest_notification_at` for the retention deadline / staleness — not by
    /// `now`. Pre-fix the call site passed `now` to `group_cohort` (so the
    /// cohort was always `PostGrouping`) and performed no reset (so a stale
    /// group accumulated forever). This drives a stale, pre-cutoff nil-id group
    /// through the evaluation and asserts both defects are fixed.
    #[test]
    fn stale_nil_id_group_touch_uses_group_history_and_flags_reset() {
        let cutoff = DateTime::<Utc>::from_timestamp(NOTIFICATION_GROUPING_3863_CUTOFF_UNIX, 0)
            .expect("cutoff constant is a valid timestamp");
        // A long-lived group: created before the #3863 cutoff and idle well past
        // the retention window as of `now`.
        let created_at = cutoff - Duration::days(5);
        let now = cutoff + Duration::days(365);
        let latest_notification_at = now - Duration::days(NIL_ID_GROUP_RETENTION_DAYS + 1);

        let touch = evaluate_nil_id_group_touch(created_at, latest_notification_at, now);

        assert_eq!(
            touch.cohort,
            GroupCohort::PreGrouping,
            "cohort must reflect the group's created_at, not now (a pre-cutoff \
             group is PreGrouping even when touched long after the cutoff)"
        );
        assert_eq!(
            touch.retention_deadline,
            nil_id_group_retention_deadline(latest_notification_at),
            "the retention deadline must be derived from the group's last \
             activity, not from now"
        );
        assert!(
            touch.needs_reset,
            "a nil-id group idle past the retention window must be flagged for \
             reset so the retention constants have a real consumer"
        );

        // A group last touched inside the window is not reset, and a group
        // created at/after the cutoff is bucketed as PostGrouping.
        let fresh =
            evaluate_nil_id_group_touch(cutoff + Duration::days(1), now - Duration::days(1), now);
        assert_eq!(fresh.cohort, GroupCohort::PostGrouping);
        assert!(
            !fresh.needs_reset,
            "a nil-id group touched inside the retention window must not be reset"
        );
    }

    /// Characterization: the full `NotificationType → event_type` table. These
    /// strings are a cross-boundary contract — they key granular notification
    /// preferences in the DB (`as_event_type` feeds `get_user_event_preference`)
    /// and are matched by clients — so every variant's string is pinned here,
    /// not just the three spot-checked in `test_notification_type_event_type`.
    /// The `match` in `as_event_type` is exhaustive, so adding a variant without
    /// a string is a compile error; this test additionally guards the *value* of
    /// each string against an accidental rename.
    #[test]
    fn as_event_type_pins_every_variant_string() {
        use NotificationType::*;
        let cases = [
            (AnnouncementPublished, "announcement.published"),
            (
                AnnouncementAcknowledgmentRequired,
                "announcement.acknowledgment_required",
            ),
            (VoteStarted, "vote.started"),
            (VoteEndingSoon, "vote.ending_soon"),
            (VoteClosed, "vote.closed"),
            (VoteResultsAvailable, "vote.results_available"),
            (MeterReadingDue, "meter.reading_due"),
            (PaymentDue, "payment.due"),
            (PaymentOverdue, "payment.overdue"),
            (VoteReminderNotVoted, "vote.reminder_not_voted"),
            (SessionExpiringSoon, "session.expiring_soon"),
            (WorkflowAction, "workflow.action"),
        ];
        for (ty, expected) in cases {
            assert_eq!(ty.as_event_type(), expected, "event_type string for {ty:?}");
        }
    }

    /// `push_entity_type` deep-links only the two tappable categories
    /// (Announcements, Votes). Everything else — System (meter / session /
    /// workflow) and Financial (payments) — returns `None`, so the mobile app
    /// gets no `type`/`id` tap target. Pins the category→link mapping directly
    /// rather than only through `to_push_notification`.
    #[test]
    fn push_entity_type_links_only_announcements_and_votes() {
        assert_eq!(
            push_entity_type(NotificationType::AnnouncementPublished),
            Some("announcement")
        );
        assert_eq!(
            push_entity_type(NotificationType::AnnouncementAcknowledgmentRequired),
            Some("announcement")
        );
        assert_eq!(push_entity_type(NotificationType::VoteClosed), Some("vote"));
        assert_eq!(push_entity_type(NotificationType::PaymentOverdue), None);
        assert_eq!(push_entity_type(NotificationType::MeterReadingDue), None);
        assert_eq!(
            push_entity_type(NotificationType::SessionExpiringSoon),
            None
        );
        assert_eq!(push_entity_type(NotificationType::WorkflowAction), None);
    }

    /// Characterization: for a category the mobile app does not deep-link
    /// (Financial / System → `push_entity_type` is `None`),
    /// `to_push_notification` still attaches `entity_id` to `data`, but omits the
    /// `type`/`id` tap-routing pair. The two are built from independent
    /// conditions in `to_push_notification` (`entity_id` on `Some(id)`, the
    /// routing pair additionally on `entity_type.is_some()`), so a refactor that
    /// folds them together would silently drop the entity id for payment / meter
    /// / session pushes.
    #[test]
    fn push_data_carries_entity_id_without_routing_pair_for_non_linked_category() {
        let user_id = Uuid::new_v4();
        let invoice_id = Uuid::new_v4();
        let notification = Notification {
            notification_type: NotificationType::PaymentDue,
            title: "Payment Reminder".to_string(),
            body: "Due soon".to_string(),
            data: serde_json::json!({ "invoice_id": invoice_id }),
            channels: vec![NotificationChannel::Push],
        };

        let push = to_push_notification(user_id, &notification, Some(invoice_id));
        assert_eq!(push.category, NotificationCategory::Financial);
        let data = push.data.expect("data payload");
        // entity_id is attached whenever an id is present, regardless of category.
        assert_eq!(data["entity_id"], invoice_id.to_string());
        assert_eq!(data["event_type"], "payment.due");
        // The tap-routing `type`/`id` pair is only added for deep-linked
        // categories, so it must be absent for a Financial push.
        assert!(
            data.get("type").is_none(),
            "a non-linked category must not set the routing `type`"
        );
        assert!(
            data.get("id").is_none(),
            "a non-linked category must not set the routing `id`"
        );
    }

    /// Characterization: when a notification's `data` is not a JSON object,
    /// `to_push_notification` starts from a fresh map — the non-object payload is
    /// dropped — but still injects `event_type` and, for a deep-linked category,
    /// the `type`/`id` routing pair. Pins the `_ => serde_json::Map::new()`
    /// fallback arm of the `data` match.
    #[test]
    fn push_data_falls_back_to_fresh_map_for_non_object_data() {
        let user_id = Uuid::new_v4();
        let vote_id = Uuid::new_v4();
        let notification = Notification {
            notification_type: NotificationType::VoteStarted,
            title: "New vote".to_string(),
            body: "Roof".to_string(),
            data: serde_json::Value::Null, // not an object → fresh-map fallback
            channels: vec![NotificationChannel::Push],
        };

        let push = to_push_notification(user_id, &notification, Some(vote_id));
        let data = push.data.expect("data payload");
        assert!(
            data.is_object(),
            "non-object data must be replaced by a fresh object map"
        );
        assert_eq!(data["event_type"], "vote.started");
        // A deep-linked category still gets its routing pair even from a fresh map.
        assert_eq!(data["type"], "vote");
        assert_eq!(data["id"], vote_id.to_string());
    }

    /// Characterization: `claim_send_in_cache` evicts entries older than twice
    /// the dedup window on every call (the `retain` sweep), so the cache cannot
    /// grow without bound. A later claim for an unrelated key sweeps out a stamp
    /// that is more than `2 × window` old, while a stamp still inside that span
    /// is retained.
    #[test]
    fn claim_send_evicts_entries_older_than_twice_the_window() {
        let mut cache = std::collections::HashMap::new();
        let key_a = dedup_key();
        let key_b = dedup_key();
        let t0 = Utc::now();

        assert!(!claim_send_in_cache(&mut cache, key_a.clone(), 300, t0));
        assert_eq!(cache.len(), 1);

        // A claim for a different key more than 2× the window later evicts the
        // stale stamp for key_a as a side effect of the retain sweep.
        let later = t0 + Duration::seconds(300 * 2 + 1);
        assert!(!claim_send_in_cache(&mut cache, key_b.clone(), 300, later));
        assert!(
            !cache.contains_key(&key_a),
            "a stamp older than twice the window must be evicted"
        );
        assert!(
            cache.contains_key(&key_b),
            "the just-claimed key must remain in the cache"
        );
        assert_eq!(cache.len(), 1);
    }
}

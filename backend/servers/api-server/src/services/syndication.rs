//! Syndication service (Epic 105: Portal Syndication).
//!
//! Story 105.1: Syndication Job Queue
//! Story 105.2: Status Change Propagation

use db::models::{
    listing_portal, listing_status, syndication_job_type, syndication_status, CreateBackgroundJob,
    Listing, ListingSyndication, SyndicationJobPayload,
};
use db::repositories::{BackgroundJobRepository, ListingRepository};
use serde_json::json;
use uuid::Uuid;

/// Syndication queue name for background jobs.
pub const SYNDICATION_QUEUE: &str = "syndication";

/// Worker identifier recorded on claimed syndication jobs.
const SYNDICATION_WORKER_ID: &str = "api-server-syndication-drain";

/// Reason recorded when a syndication job cannot be fulfilled because no
/// outbound portal API integration exists yet.
///
/// There is no real portal client anywhere in the backend
/// (`integrations::portals::PortalClient` is itself a stub), so the processor
/// cannot actually publish/update/remove a listing on an external portal. This
/// string is surfaced both in the background-job error and in
/// `listing_syndications.last_error`, so the unimplemented work is observable
/// rather than hidden behind a fabricated `SYNCED` status.
const PORTAL_INTEGRATION_UNIMPLEMENTED: &str =
    "outbound portal syndication is not implemented: no API client is configured for this portal";

/// Configuration for the syndication queue drain worker.
#[derive(Debug, Clone)]
pub struct SyndicationDrainConfig {
    /// When false, the worker does nothing.
    pub enabled: bool,
    /// How often to poll the queue.
    pub poll_interval_secs: u64,
    /// Max jobs processed per tick.
    pub batch_limit: usize,
}

impl Default for SyndicationDrainConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_interval_secs: 30,
            batch_limit: 50,
        }
    }
}

impl SyndicationDrainConfig {
    /// Build from `SYNDICATION_DRAIN_ENABLED` / `SYNDICATION_DRAIN_INTERVAL_SECS`.
    pub fn from_env() -> Self {
        let d = Self::default();
        Self {
            enabled: std::env::var("SYNDICATION_DRAIN_ENABLED")
                .map(|v| v != "false" && v != "0")
                .unwrap_or(d.enabled),
            poll_interval_secs: std::env::var("SYNDICATION_DRAIN_INTERVAL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|&n| n > 0)
                .unwrap_or(d.poll_interval_secs),
            ..d
        }
    }
}

/// Spawn the background task that periodically drains the syndication queue.
pub fn spawn_drain_worker(
    service: SyndicationService,
    config: SyndicationDrainConfig,
) -> tokio::task::JoinHandle<()> {
    if !config.enabled {
        tracing::info!("Syndication drain worker disabled - not starting");
        return tokio::spawn(async {});
    }
    tracing::info!(
        poll_interval_secs = config.poll_interval_secs,
        "Syndication drain worker started"
    );
    spawn_drain_loop(move || {
        let service = service.clone();
        let batch_limit = config.batch_limit;
        let poll_interval_secs = config.poll_interval_secs;
        async move {
            let mut ticker =
                tokio::time::interval(std::time::Duration::from_secs(poll_interval_secs));
            loop {
                ticker.tick().await;
                match service.drain_queue(batch_limit).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!(processed = n, "Drained syndication jobs"),
                    Err(e) => tracing::error!(error = %e, "Syndication drain tick failed"),
                }
            }
        }
    })
}

/// Spawn the syndication drain poll loop under panic supervision.
///
/// Extracted from [`spawn_drain_worker`] so the supervision wiring is unit
/// testable without a live DB. The loop runs via
/// [`spawn_background_worker`](super::spawn_background_worker) ->
/// [`common::tasks::spawn_supervised`] rather than a bare `tokio::spawn`, so a
/// panic inside a tick (a bug in `drain_queue` or anything it calls) is caught,
/// logged + counted (`supervised_worker_panics_total`) and the loop restarted
/// instead of unwinding into the dropped `JoinHandle` and silently killing
/// syndication for the rest of the process. `make_future` is the per-attempt
/// loop factory, re-invoked once per restart.
fn spawn_drain_loop<F, Fut>(make_future: F) -> tokio::task::JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    super::spawn_background_worker("api-server.syndication-drain", make_future)
}

/// Portal status mapping from internal status to portal-specific status.
pub struct PortalStatusMapping {
    /// Internal status
    pub internal_status: &'static str,
    /// Mapped status for Reality Portal
    pub reality_portal: &'static str,
    /// Mapped status for SReality
    pub sreality: &'static str,
    /// Mapped status for Bezrealitky
    pub bezrealitky: &'static str,
    /// Mapped status for Nehnutelnosti.sk
    pub nehnutelnosti: &'static str,
}

/// Get portal-specific status mapping.
pub fn get_status_mapping(internal_status: &str) -> Option<PortalStatusMapping> {
    match internal_status {
        listing_status::ACTIVE => Some(PortalStatusMapping {
            internal_status: listing_status::ACTIVE,
            reality_portal: "active",
            sreality: "published",
            bezrealitky: "visible",
            nehnutelnosti: "online",
        }),
        listing_status::PAUSED => Some(PortalStatusMapping {
            internal_status: listing_status::PAUSED,
            reality_portal: "paused",
            sreality: "hidden",
            bezrealitky: "hidden",
            nehnutelnosti: "offline",
        }),
        listing_status::SOLD => Some(PortalStatusMapping {
            internal_status: listing_status::SOLD,
            reality_portal: "sold",
            sreality: "sold",
            bezrealitky: "sold",
            nehnutelnosti: "sold",
        }),
        listing_status::RENTED => Some(PortalStatusMapping {
            internal_status: listing_status::RENTED,
            reality_portal: "rented",
            sreality: "rented",
            bezrealitky: "rented",
            nehnutelnosti: "rented",
        }),
        listing_status::ARCHIVED => Some(PortalStatusMapping {
            internal_status: listing_status::ARCHIVED,
            reality_portal: "archived",
            sreality: "removed",
            bezrealitky: "removed",
            nehnutelnosti: "removed",
        }),
        _ => None,
    }
}

/// Get the portal-specific status for a given portal.
pub fn get_portal_status(internal_status: &str, portal: &str) -> Option<&'static str> {
    let mapping = get_status_mapping(internal_status)?;

    match portal {
        listing_portal::REALITY_PORTAL => Some(mapping.reality_portal),
        listing_portal::SREALITY => Some(mapping.sreality),
        listing_portal::BEZREALITKY => Some(mapping.bezrealitky),
        listing_portal::NEHNUTELNOSTI => Some(mapping.nehnutelnosti),
        _ => None,
    }
}

/// Syndication service for managing portal syndication jobs.
#[derive(Clone)]
pub struct SyndicationService {
    background_job_repo: BackgroundJobRepository,
    listing_repo: ListingRepository,
}

impl SyndicationService {
    /// Create a new SyndicationService.
    pub fn new(
        background_job_repo: BackgroundJobRepository,
        listing_repo: ListingRepository,
    ) -> Self {
        Self {
            background_job_repo,
            listing_repo,
        }
    }

    /// Create syndication jobs for publishing a listing to specified portals (Story 105.1).
    ///
    /// Creates one background job per portal for async processing.
    pub async fn create_publish_jobs(
        &self,
        listing: &Listing,
        portals: &[String],
        created_by: Option<Uuid>,
    ) -> Result<Vec<Uuid>, String> {
        let mut job_ids = Vec::new();

        for portal in portals {
            let payload = SyndicationJobPayload {
                listing_id: listing.id,
                portal: portal.clone(),
                operation: syndication_job_type::PUBLISH.to_string(),
                previous_status: None,
                new_status: Some(listing.status.clone()),
                organization_id: listing.organization_id,
            };

            let job_data = CreateBackgroundJob {
                job_type: syndication_job_type::PUBLISH.to_string(),
                priority: Some(5), // Normal priority for publish
                payload: serde_json::to_value(&payload).map_err(|e| e.to_string())?,
                scheduled_at: None, // Run immediately
                queue: Some(SYNDICATION_QUEUE.to_string()),
                max_attempts: Some(3),
                org_id: listing.organization_id,
            };

            let job = self
                .background_job_repo
                .create(job_data, created_by)
                .await
                .map_err(|e| format!("Failed to create job for portal {}: {}", portal, e))?;

            job_ids.push(job.id);

            tracing::info!(
                listing_id = %listing.id,
                portal = %portal,
                job_id = %job.id,
                "Created syndication publish job"
            );
        }

        Ok(job_ids)
    }

    /// Create status change propagation jobs (Story 105.2).
    ///
    /// When a listing status changes, propagate the change to all syndicated portals.
    pub async fn create_status_change_jobs(
        &self,
        listing: &Listing,
        previous_status: &str,
        new_status: &str,
        created_by: Option<Uuid>,
    ) -> Result<Vec<Uuid>, String> {
        // Get all active syndications for this listing
        let syndications = self
            .listing_repo
            .get_syndications_for_status_propagation(listing.id)
            .await
            .map_err(|e| format!("Failed to get syndications: {}", e))?;

        let mut job_ids = Vec::new();

        for syndication in syndications {
            // Determine the operation based on status change
            let operation = if new_status == listing_status::ARCHIVED
                || new_status == listing_status::SOLD
                || new_status == listing_status::RENTED
            {
                syndication_job_type::REMOVE
            } else {
                syndication_job_type::STATUS_CHANGE
            };

            let payload = SyndicationJobPayload {
                listing_id: listing.id,
                portal: syndication.portal.clone(),
                operation: operation.to_string(),
                previous_status: Some(previous_status.to_string()),
                new_status: Some(new_status.to_string()),
                organization_id: listing.organization_id,
            };

            // Higher priority for status changes (they should be processed quickly)
            let priority = match new_status {
                listing_status::SOLD | listing_status::RENTED => 10, // Highest
                listing_status::ARCHIVED => 8,
                listing_status::PAUSED => 6,
                _ => 5,
            };

            let job_data = CreateBackgroundJob {
                job_type: operation.to_string(),
                priority: Some(priority),
                payload: serde_json::to_value(&payload).map_err(|e| e.to_string())?,
                scheduled_at: None,
                queue: Some(SYNDICATION_QUEUE.to_string()),
                max_attempts: Some(3),
                org_id: listing.organization_id,
            };

            let job = self
                .background_job_repo
                .create(job_data, created_by)
                .await
                .map_err(|e| {
                    format!(
                        "Failed to create status change job for portal {}: {}",
                        syndication.portal, e
                    )
                })?;

            job_ids.push(job.id);

            tracing::info!(
                listing_id = %listing.id,
                portal = %syndication.portal,
                job_id = %job.id,
                previous_status = %previous_status,
                new_status = %new_status,
                "Created syndication status change job"
            );
        }

        Ok(job_ids)
    }

    /// Create an update job for a listing on a specific portal.
    pub async fn create_update_job(
        &self,
        listing: &Listing,
        syndication: &ListingSyndication,
        created_by: Option<Uuid>,
    ) -> Result<Uuid, String> {
        let payload = SyndicationJobPayload {
            listing_id: listing.id,
            portal: syndication.portal.clone(),
            operation: syndication_job_type::UPDATE.to_string(),
            previous_status: None,
            new_status: Some(listing.status.clone()),
            organization_id: listing.organization_id,
        };

        let job_data = CreateBackgroundJob {
            job_type: syndication_job_type::UPDATE.to_string(),
            priority: Some(3), // Lower priority for updates
            payload: serde_json::to_value(&payload).map_err(|e| e.to_string())?,
            scheduled_at: None,
            queue: Some(SYNDICATION_QUEUE.to_string()),
            max_attempts: Some(3),
            org_id: listing.organization_id,
        };

        let job = self
            .background_job_repo
            .create(job_data, created_by)
            .await
            .map_err(|e| {
                format!(
                    "Failed to create update job for portal {}: {}",
                    syndication.portal, e
                )
            })?;

        tracing::info!(
            listing_id = %listing.id,
            portal = %syndication.portal,
            job_id = %job.id,
            "Created syndication update job"
        );

        Ok(job.id)
    }

    /// Process a syndication job claimed from the queue.
    ///
    /// **No outbound portal integration is implemented.** There is no real API
    /// client for any configured portal — `integrations::portals::PortalClient`
    /// is itself a stub — so this cannot actually publish, update, or remove a
    /// listing on an external portal.
    ///
    /// This method used to *pretend* it had succeeded: for a PUBLISH job it
    /// minted a fabricated external ID and wrote `syndication_status::SYNCED`,
    /// which made the dashboard report a listing as live on
    /// SReality/Bezrealitky/etc. when nothing had ever been sent — a silent
    /// no-op that corrupted the syndication state. Instead of hiding the gap, it
    /// now records an explicit `FAILED` status with an actionable `last_error`,
    /// invents no external ID, logs a warning, and returns an error so the
    /// unfulfilled job is surfaced (the drain finalizes it as failed and the DB
    /// re-queues it until `max_attempts` is exhausted).
    ///
    /// For the operations that push the full listing body to a portal
    /// (`PUBLISH` / `UPDATE`) it also builds the outbound request body via
    /// [`Self::build_listing_payload`] and surfaces it (logged at debug, and
    /// summarised in `last_error`). That keeps the only payload-construction
    /// code path exercised and the would-be request observable, so when a real
    /// portal client is finally wired in the body it needs is already assembled
    /// here rather than sitting as untested dead scaffolding.
    pub async fn process_syndication_job(
        &self,
        payload: &SyndicationJobPayload,
    ) -> Result<String, String> {
        // Verify the listing exists before touching syndication state.
        let listing = self
            .listing_repo
            .find_by_id(payload.listing_id)
            .await
            .map_err(|e| format!("Failed to find listing: {}", e))?
            .ok_or_else(|| "Listing not found".to_string())?;

        // Reject unknown operations distinctly so a typo doesn't get lumped in
        // with the "not implemented" reason below.
        match payload.operation.as_str() {
            syndication_job_type::PUBLISH
            | syndication_job_type::STATUS_CHANGE
            | syndication_job_type::UPDATE
            | syndication_job_type::REMOVE => {}
            other => return Err(format!("Unknown operation: {}", other)),
        }

        let mut reason = format!(
            "{} (portal={}, operation={})",
            PORTAL_INTEGRATION_UNIMPLEMENTED, payload.portal, payload.operation
        );

        // PUBLISH / UPDATE are the operations that send the full listing body to
        // the portal. Build the request body a real portal client would POST so
        // the would-be request is observable alongside the "not implemented"
        // failure. Nothing is transmitted (there is no outbound client), so no
        // external ID is minted and the job still fails honestly.
        if matches!(
            payload.operation.as_str(),
            syndication_job_type::PUBLISH | syndication_job_type::UPDATE
        ) {
            let listing_payload = self.build_listing_payload(&listing);
            let field_count = listing_payload
                .as_object()
                .map(|fields| fields.len())
                .unwrap_or(0);
            tracing::debug!(
                listing_id = %payload.listing_id,
                portal = %payload.portal,
                operation = %payload.operation,
                payload = %listing_payload,
                "Prepared outbound portal listing payload (not sent: no portal client configured)"
            );
            reason.push_str(&format!(
                "; prepared outbound listing payload ({} fields) but no portal client is configured to send it",
                field_count
            ));
        }

        tracing::warn!(
            listing_id = %payload.listing_id,
            portal = %payload.portal,
            operation = %payload.operation,
            "Syndication job not processed: no outbound portal API integration; \
             marking FAILED instead of fabricating a synced status"
        );

        // Record the honest state — this syndication is NOT live on the portal.
        // Do not invent an external ID; surface the reason via `last_error`.
        self.listing_repo
            .update_syndication_status(
                payload.listing_id,
                &payload.portal,
                syndication_status::FAILED,
                None,
                Some(&reason),
            )
            .await
            .map_err(|e| format!("Failed to update syndication status: {}", e))?;

        Err(reason)
    }

    /// Drain up to `limit` due jobs from the syndication queue.
    ///
    /// Each job is claimed atomically (`claim_background_job` uses
    /// `FOR UPDATE SKIP LOCKED`, so replicas never double-process), run through
    /// [`Self::process_syndication_job`], then completed or failed (the DB
    /// function re-queues it until `max_attempts` is exhausted). Returns the
    /// number of jobs claimed.
    pub async fn drain_queue(&self, limit: usize) -> Result<usize, String> {
        let mut processed = 0;
        while processed < limit {
            let Some(job) = self
                .background_job_repo
                .claim_job(SYNDICATION_QUEUE, SYNDICATION_WORKER_ID, None)
                .await
                .map_err(|e| format!("Failed to claim syndication job: {}", e))?
            else {
                break;
            };
            processed += 1;

            let outcome = match serde_json::from_value::<SyndicationJobPayload>(job.payload.clone())
            {
                Ok(payload) => self.process_syndication_job(&payload).await,
                Err(e) => Err(format!("Invalid syndication job payload: {}", e)),
            };

            let finalize = match outcome {
                Ok(external_id) => {
                    self.background_job_repo
                        .complete_job(job.id, Some(json!({ "result": external_id })))
                        .await
                }
                Err(msg) => {
                    tracing::warn!(job_id = %job.id, error = %msg, "Syndication job failed");
                    self.background_job_repo.fail_job(job.id, &msg, None).await
                }
            };
            if let Err(e) = finalize {
                tracing::error!(job_id = %job.id, error = %e, "Failed to finalize syndication job");
            }
        }
        Ok(processed)
    }

    /// Get queue statistics for syndication jobs.
    pub async fn get_queue_stats(&self) -> Result<db::models::BackgroundJobQueueStats, String> {
        self.background_job_repo
            .get_queue_stats(SYNDICATION_QUEUE)
            .await
            .map_err(|e| format!("Failed to get queue stats: {}", e))
    }

    /// Build the listing data payload for portal APIs.
    pub fn build_listing_payload(&self, listing: &Listing) -> serde_json::Value {
        json!({
            "id": listing.id,
            "title": listing.title,
            "description": listing.description,
            "property_type": listing.property_type,
            "transaction_type": listing.transaction_type,
            "price": listing.price.to_string(),
            "currency": listing.currency,
            "is_negotiable": listing.is_negotiable,
            "size_sqm": listing.size_sqm.map(|d| d.to_string()),
            "rooms": listing.rooms,
            "bathrooms": listing.bathrooms,
            "floor": listing.floor,
            "total_floors": listing.total_floors,
            "address": {
                "street": listing.street,
                "city": listing.city,
                "postal_code": listing.postal_code,
                "country": listing.country,
            },
            "location": {
                "latitude": listing.latitude.map(|d| d.to_string()),
                "longitude": listing.longitude.map(|d| d.to_string()),
            },
            "features": listing.features,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    /// Regression guard for the syndication drain worker's panic supervision.
    ///
    /// The drain poll loop is spawned through [`spawn_drain_loop`], which must
    /// wrap the loop in panic supervision (`spawn_background_worker` ->
    /// `common::tasks::spawn_supervised`) so a panic on one tick is caught,
    /// logged + counted and the loop **restarted**. Under a bare
    /// `tokio::spawn`, the first panic unwinds into the dropped `JoinHandle`,
    /// the loop dies silently, the second attempt never runs, and this test
    /// times out — which is exactly the "worker silently gone, no retry"
    /// failure this guard pins.
    #[tokio::test]
    async fn supervised_drain_restarts_after_a_panicking_tick() {
        let attempts = Arc::new(AtomicU32::new(0));
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        let done_tx = Arc::new(Mutex::new(Some(done_tx)));

        let attempts_f = attempts.clone();
        let done_f = done_tx.clone();
        let _handle = spawn_drain_loop(move || {
            let n = attempts_f.fetch_add(1, Ordering::SeqCst);
            let done = done_f.clone();
            async move {
                if n == 0 {
                    // First attempt: a panic on the tick, as a buggy
                    // `drain_queue` (or anything it calls) could raise.
                    panic!("boom on first syndication drain tick");
                }
                // Restarted attempt: signal success, then idle forever so the
                // supervisor sees a still-running worker (mirrors the real
                // never-returning poll loop).
                if let Some(tx) = done.lock().unwrap().take() {
                    let _ = tx.send(());
                }
                std::future::pending::<()>().await;
            }
        });

        let got = tokio::time::timeout(std::time::Duration::from_secs(5), done_rx).await;
        assert!(
            matches!(got, Ok(Ok(()))),
            "the supervised drain loop must restart and run a second tick after a \
             panic — the worker must not silently die (ran {} attempt(s))",
            attempts.load(Ordering::SeqCst)
        );
    }

    #[test]
    fn test_get_portal_status() {
        assert_eq!(
            get_portal_status(listing_status::ACTIVE, listing_portal::REALITY_PORTAL),
            Some("active")
        );
        assert_eq!(
            get_portal_status(listing_status::ACTIVE, listing_portal::SREALITY),
            Some("published")
        );
        assert_eq!(
            get_portal_status(listing_status::SOLD, listing_portal::BEZREALITKY),
            Some("sold")
        );
        assert_eq!(
            get_portal_status(listing_status::ARCHIVED, listing_portal::NEHNUTELNOSTI),
            Some("removed")
        );
        assert_eq!(get_portal_status(listing_status::DRAFT, "unknown"), None);
    }

    #[test]
    fn test_get_status_mapping() {
        let mapping = get_status_mapping(listing_status::PAUSED).unwrap();
        assert_eq!(mapping.internal_status, listing_status::PAUSED);
        assert_eq!(mapping.reality_portal, "paused");
        assert_eq!(mapping.sreality, "hidden");

        assert!(get_status_mapping(listing_status::DRAFT).is_none());
    }
}

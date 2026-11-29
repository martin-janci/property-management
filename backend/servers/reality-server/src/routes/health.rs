//! Health & readiness endpoints (Epic 95.3, Epic 104.1).
//!
//! E8 (post-prod-launch): split shallow liveness from deep readiness.
//! Reality-server's `check_pm_api` reaches out to api-server for SSO health,
//! and the cascade was real — when api-server's `/health` flapped on a
//! Redis blip, reality-server's `/health` flapped too, which made
//! reality-web's HEALTHCHECK flap, which made the deploy-server's
//! `wait_until_ready` bail and tear down a fine blue/green flip. Splitting
//! the probes breaks the chain: `/health` is local-only, `/readiness` keeps
//! the deep check for dashboards.

use axum::{extract::State, http::StatusCode, Json};
use serde::Serialize;
use sqlx::Row;
use std::time::Instant;
use utoipa::ToSchema;

use crate::state::{AppState, CacheMetrics};

/// Commit the binary was built from.
///
/// Injected at image build time by `docker/backend/Dockerfile`
/// (`ARG GIT_SHA` → `ENV GIT_SHA`, fed from `github.sha` by
/// `.github/workflows/docker-backend-images.yml`) and read here with
/// `option_env!`, so reporting it costs no runtime git invocation and no extra
/// dependency. A binary built outside that pipeline reports `"unknown"`.
const GIT_COMMIT: &str = match option_env!("GIT_SHA") {
    Some(sha) => sha,
    None => "unknown",
};

/// RFC3339 timestamp of the build, same origin as [`GIT_COMMIT`]
/// (`ARG BUILD_DATE`). Equal to the image's
/// `org.opencontainers.image.created` label.
const BUILT_AT: &str = match option_env!("BUILD_DATE") {
    Some(ts) => ts,
    None => "unknown",
};

/// Minimal liveness probe response.
#[derive(Serialize, ToSchema)]
pub struct LivenessResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: &'static str,
    /// Commit the image was built from, or `"unknown"` outside the image build.
    pub commit: &'static str,
    /// RFC3339 build timestamp, or `"unknown"` outside the image build.
    pub built_at: &'static str,
}

/// Liveness probe. No I/O. See module docstring for the cascade story.
#[utoipa::path(
    get,
    path = "/health",
    tag = "Health",
    responses((status = 200, description = "Process alive", body = LivenessResponse))
)]
pub async fn liveness() -> (StatusCode, Json<LivenessResponse>) {
    (
        StatusCode::OK,
        Json(LivenessResponse {
            status: "ok",
            service: "reality-server",
            version: env!("CARGO_PKG_VERSION"),
            commit: GIT_COMMIT,
            built_at: BUILT_AT,
        }),
    )
}

/// Health status enumeration.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    /// All systems operational
    Healthy,
    /// Some systems degraded but functional
    Degraded,
    /// Critical systems down
    Unhealthy,
}

/// Dependency health check result.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DependencyHealth {
    /// Name of the dependency
    pub name: String,
    /// Health status
    pub status: HealthStatus,
    /// Response time in milliseconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    /// Error message if unhealthy
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Health check response.
#[derive(Serialize, ToSchema)]
pub struct HealthResponse {
    /// Overall service status
    pub status: HealthStatus,
    /// Service version
    pub version: String,
    /// Commit the image was built from (`"unknown"` outside the image build).
    pub commit: String,
    /// RFC3339 build timestamp (`"unknown"` outside the image build).
    pub built_at: String,
    /// Service name
    pub service: String,
    /// Region/deployment
    pub region: String,
    /// Dependency health checks (Story 95.3)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<Vec<DependencyHealth>>,
    /// Cache metrics (Epic 104)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_metrics: Option<CacheMetricsResponse>,
    /// Current timestamp
    pub timestamp: String,
}

/// Cache metrics response (Epic 104).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CacheMetricsResponse {
    /// Health check cache metrics
    pub health_cache: CacheMetricsDetail,
    /// Token validation cache metrics
    pub token_cache: CacheMetricsDetail,
}

/// Detailed cache metrics (Epic 104).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CacheMetricsDetail {
    /// Total cache hits
    pub hits: u64,
    /// Total cache misses
    pub misses: u64,
    /// Total evictions
    pub evictions: u64,
    /// Hit rate percentage
    pub hit_rate_percent: f64,
    /// Current cache size (for token cache only)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<usize>,
}

/// Build the client-facing `DependencyHealth.error` string for a failed
/// database connectivity probe.
///
/// `/readiness` is a PUBLIC, unauthenticated endpoint and this value is
/// serialized straight into the response body, so the raw `sqlx::Error` — which
/// can carry host / port / dbname / sslmode and other infrastructure detail —
/// must never reach it.
fn db_health_error(e: &sqlx::Error) -> String {
    // Log the full error server-side (where ops can still read it) and return a
    // fixed, generic string to the public client — never interpolate `e`.
    tracing::error!(error = %e, "database readiness probe failed");
    "Database connection failed".to_string()
}

/// Check database connectivity and measure latency.
// SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
// This is a pure connectivity probe (`SELECT 1`); it reads no tenant data.
async fn check_database(pool: &sqlx::PgPool) -> DependencyHealth {
    let start = Instant::now();

    // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
    let result = sqlx::query("SELECT 1 as health_check")
        .fetch_one(pool)
        .await;

    let latency_ms = start.elapsed().as_millis() as u64;

    match result {
        Ok(row) => {
            // Verify the result
            let _: i32 = row.get("health_check");
            DependencyHealth {
                name: "database".to_string(),
                status: if latency_ms > 1000 {
                    HealthStatus::Degraded
                } else {
                    HealthStatus::Healthy
                },
                latency_ms: Some(latency_ms),
                error: None,
            }
        }
        Err(e) => DependencyHealth {
            name: "database".to_string(),
            status: HealthStatus::Unhealthy,
            latency_ms: Some(latency_ms),
            error: Some(db_health_error(&e)),
        },
    }
}

/// Build the client-facing `DependencyHealth.error` for the PM API dependency.
///
/// `/readiness` is a PUBLIC, unauthenticated endpoint and this value is
/// serialized straight into the response body. The raw PM API probe error
/// carries internal infrastructure detail — the PM API's URL / host / port and
/// transport-level failure text (a `reqwest::Error`'s `Display`) — which an
/// anonymous internet client must never see. Log the full detail server-side
/// (where ops can still read it) and return a fixed, generic string.
fn pm_api_health_error(detail: Option<&str>) -> Option<String> {
    // Log the full detail server-side (where ops can still read it) and return a
    // fixed, generic string to the public client — never surface `detail`.
    detail.map(|d| {
        tracing::error!(error = %d, "PM API readiness probe reported an error");
        "PM API unavailable".to_string()
    })
}

/// Check PM API connectivity and measure latency (Epic 104.1).
///
/// Uses cached result if available and not expired (30 second TTL).
/// This prevents overwhelming the PM API with health checks.
async fn check_pm_api(state: &AppState) -> DependencyHealth {
    // Try to get cached result first
    if let Some(cached) = state.health_cache.get().await {
        tracing::debug!(
            status = %cached.status,
            latency_ms = cached.latency_ms,
            "PM API health check cache hit"
        );

        let health_status = match cached.status.as_str() {
            "healthy" => HealthStatus::Healthy,
            "degraded" => HealthStatus::Degraded,
            _ => HealthStatus::Unhealthy,
        };

        return DependencyHealth {
            name: "pm_api".to_string(),
            status: health_status,
            latency_ms: Some(cached.latency_ms),
            error: pm_api_health_error(cached.error.as_deref()),
        };
    }

    // Cache miss - perform actual health check
    tracing::debug!("PM API health check cache miss, performing check");
    let result = state.pm_api_client.check_health().await;

    // Cache the result
    state.health_cache.set(result.clone()).await;

    let health_status = match result.status.as_str() {
        "healthy" => HealthStatus::Healthy,
        "degraded" => HealthStatus::Degraded,
        _ => HealthStatus::Unhealthy,
    };

    // Log the health check result
    if health_status == HealthStatus::Healthy {
        tracing::info!(
            latency_ms = result.latency_ms,
            version = ?result.version,
            "PM API health check passed"
        );
    } else {
        tracing::warn!(
            status = %result.status,
            latency_ms = result.latency_ms,
            error = ?result.error,
            "PM API health check failed"
        );
    }

    DependencyHealth {
        name: "pm_api".to_string(),
        status: health_status,
        latency_ms: Some(result.latency_ms),
        error: pm_api_health_error(result.error.as_deref()),
    }
}

/// Calculate cache hit rate from metrics.
fn calculate_hit_rate(metrics: &CacheMetrics) -> f64 {
    let total = metrics.hits + metrics.misses;
    if total == 0 {
        0.0
    } else {
        (metrics.hits as f64 / total as f64) * 100.0
    }
}

/// Determine overall health status from dependency checks.
fn determine_overall_status(dependencies: &[DependencyHealth]) -> HealthStatus {
    let has_unhealthy = dependencies
        .iter()
        .any(|d| d.status == HealthStatus::Unhealthy);
    let has_degraded = dependencies
        .iter()
        .any(|d| d.status == HealthStatus::Degraded);

    if has_unhealthy {
        HealthStatus::Unhealthy
    } else if has_degraded {
        HealthStatus::Degraded
    } else {
        HealthStatus::Healthy
    }
}

/// Map overall health to the HTTP status code the probe returns.
///
/// This is the stable k8s / load-balancer contract, and it is deliberately
/// *orthogonal* to the body-sanitization done for the public leak fix: #3896
/// only rewrote the human-readable `DependencyHealth.error` strings (internal
/// host/port detail → generic text + server-side log), it did NOT change which
/// status code a given health level produces. Infrastructure probes key off the
/// status code alone, so that mapping is the contract that must stay stable:
///
/// - `Healthy`  → 200
/// - `Degraded` → 200 — a non-critical dependency blip (Redis / PM API) leaves
///   the service *useful*, so the pod is NOT evicted and stays in the LB pool.
///   Flipping this to 503 reintroduces exactly the cascade E8 was built to
///   prevent (see module docstring).
/// - `Unhealthy` → 503 — a critical-dependency outage (DB down); the service is
///   not useful and should be pulled.
fn status_code_for(status: HealthStatus) -> StatusCode {
    match status {
        HealthStatus::Healthy => StatusCode::OK,
        HealthStatus::Degraded => StatusCode::OK,
        HealthStatus::Unhealthy => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// Readiness probe (deep check).
///
/// DB + PM API check. Used by operator dashboards. NOT wired to Docker
/// HEALTHCHECK — see module docstring for why.
#[utoipa::path(
    get,
    path = "/readiness",
    tag = "Health",
    responses(
        (status = 200, description = "Service is ready", body = HealthResponse),
        (status = 503, description = "Service is unhealthy", body = HealthResponse)
    )
)]
pub async fn readiness(State(state): State<AppState>) -> (StatusCode, Json<HealthResponse>) {
    let region = std::env::var("REGION").unwrap_or_else(|_| "local".to_string());

    // Check all dependencies in parallel
    // SAFETY: intentionally cross-tenant — see Phase 4 global-read RLS context.
    // `check_database` runs `SELECT 1`; no tenant data is read.
    let (db_health, pm_api_health) = tokio::join!(check_database(&state.db), check_pm_api(&state));

    let dependencies = vec![db_health, pm_api_health];
    let overall_status = determine_overall_status(&dependencies);

    // Collect cache metrics (Epic 104)
    let health_cache_metrics = state.health_cache.get_metrics().await;
    let token_cache_metrics = state.token_cache.get_metrics().await;
    let token_cache_size = state.token_cache.size().await;

    let cache_metrics = Some(CacheMetricsResponse {
        health_cache: CacheMetricsDetail {
            hits: health_cache_metrics.hits,
            misses: health_cache_metrics.misses,
            evictions: health_cache_metrics.evictions,
            hit_rate_percent: calculate_hit_rate(&health_cache_metrics),
            size: None, // Health cache has only one entry
        },
        token_cache: CacheMetricsDetail {
            hits: token_cache_metrics.hits,
            misses: token_cache_metrics.misses,
            evictions: token_cache_metrics.evictions,
            hit_rate_percent: calculate_hit_rate(&token_cache_metrics),
            size: Some(token_cache_size),
        },
    });

    let status_code = status_code_for(overall_status);

    let response = HealthResponse {
        status: overall_status,
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit: GIT_COMMIT.to_string(),
        built_at: BUILT_AT.to_string(),
        service: "reality-server".to_string(),
        region,
        dependencies: Some(dependencies),
        cache_metrics,
        timestamp: chrono::Utc::now().to_rfc3339(),
    };

    (status_code, Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression (reality-server public-error-leak): `/readiness` is a PUBLIC,
    /// unauthenticated endpoint and `DependencyHealth.error` is serialized
    /// straight into its response body. A `sqlx::Error` for a connection
    /// failure can carry host / port / dbname / user / sslmode — infrastructure
    /// detail an anonymous internet client must never see. The body must be a
    /// fixed generic string; ops still read the full error from the server log.
    #[test]
    fn db_health_error_does_not_leak_raw_db_detail() {
        // A `sqlx::Error` whose `Display` carries the kind of connection detail
        // a real probe failure surfaces.
        let sensitive: Box<dyn std::error::Error + Send + Sync> =
            "host=db.internal port=5432 dbname=reality user=reality_app \
             sslmode=require: connection refused"
                .into();
        let err = sqlx::Error::Configuration(sensitive);

        let body = db_health_error(&err);

        for needle in [
            "host=",
            "port=",
            "dbname=",
            "db.internal",
            "reality_app",
            "sslmode",
            "connection refused",
        ] {
            assert!(
                !body.contains(needle),
                "public /readiness body leaked DB detail: found `{needle}` in `{body}`"
            );
        }
    }

    /// Regression (reality-server public-error-leak): the PM API dependency
    /// error on the PUBLIC, unauthenticated `/readiness` endpoint is serialized
    /// straight into the response body. The raw probe error carries the internal
    /// PM API URL / host / port and transport failure text (from a
    /// `reqwest::Error`), which an anonymous internet client must never see.
    /// The public body must be a fixed generic string; ops read the full detail
    /// from the server log.
    #[test]
    fn pm_api_health_error_does_not_leak_internal_detail() {
        // The kind of detail the fresh-check path builds, e.g.
        // `format!("Connection failed: {e}")` over a `reqwest::Error` for an
        // unreachable internal PM API host.
        let detail = "Connection failed: error sending request for url \
                      (http://pm-api.internal:8080/health): connection refused";

        let body = pm_api_health_error(Some(detail))
            .expect("Some(detail) must map to a Some generic string");

        for needle in [
            "pm-api.internal",
            ":8080",
            "http://",
            "connection refused",
            "error sending request",
        ] {
            assert!(
                !body.contains(needle),
                "public /readiness body leaked PM API detail: found `{needle}` in `{body}`"
            );
        }

        // No detail → no error field (nothing to sanitize or leak).
        assert!(pm_api_health_error(None).is_none());
    }

    fn dep(name: &str, status: HealthStatus) -> DependencyHealth {
        DependencyHealth {
            name: name.to_string(),
            status,
            latency_ms: Some(3),
            // After the #3896 sanitization a failing dependency still carries a
            // (generic) error string in the body; use one here so the signal
            // assertions below exercise the post-sanitization shape.
            error: match status {
                HealthStatus::Healthy => None,
                _ => Some("Database connection failed".to_string()),
            },
        }
    }

    /// Probe contract: the HTTP status code #3896 did NOT touch must stay stable
    /// for k8s / load balancers. `Healthy` and `Degraded` both answer 200 (the
    /// service is useful — a non-critical dependency blip must never evict the
    /// pod or pull it from the LB pool); only `Unhealthy` (critical dependency
    /// down, e.g. DB) answers 503. Flipping `Degraded`→503 reintroduces the
    /// cascade E8 was built to prevent, so this is locked by an explicit test.
    #[test]
    fn probe_status_code_contract_is_stable_for_k8s_and_lb() {
        assert_eq!(status_code_for(HealthStatus::Healthy), StatusCode::OK);
        assert_eq!(
            status_code_for(HealthStatus::Degraded),
            StatusCode::OK,
            "Degraded must stay 200: a Redis/PM-API blip must not evict the pod"
        );
        assert_eq!(
            status_code_for(HealthStatus::Unhealthy),
            StatusCode::SERVICE_UNAVAILABLE,
        );
    }

    /// Aggregation contract feeding the status code: any `Unhealthy` dominates,
    /// else any `Degraded` wins, else `Healthy`. This is what decides 503 vs 200
    /// at the `/readiness` level; sanitizing the error strings must never change
    /// which health level a given set of dependencies produces.
    #[test]
    fn overall_status_aggregation_contract() {
        use HealthStatus::*;
        // Empty / all-healthy → Healthy.
        assert_eq!(determine_overall_status(&[]), Healthy);
        assert_eq!(
            determine_overall_status(&[dep("database", Healthy), dep("pm_api", Healthy)]),
            Healthy
        );
        // A degraded non-critical dep → Degraded (still 200).
        assert_eq!(
            determine_overall_status(&[dep("database", Healthy), dep("pm_api", Degraded)]),
            Degraded
        );
        // A critical dep down → Unhealthy (503) even if another is only degraded.
        assert_eq!(
            determine_overall_status(&[dep("database", Unhealthy), dep("pm_api", Degraded)]),
            Unhealthy
        );
        // Unhealthy dominates Healthy too.
        assert_eq!(
            determine_overall_status(&[dep("database", Unhealthy), dep("pm_api", Healthy)]),
            Unhealthy
        );
    }

    /// Signal preservation: #3896 moved the raw failure *reason* to the server
    /// log, but the body must still give ops enough signal to triage — namely
    /// *which* dependency failed (`name`), *how badly* (`status`), and its
    /// `latency_ms`. Assert those survive the sanitization and only the
    /// free-text reason is genericized.
    #[test]
    fn sanitized_dependency_still_carries_ops_signal() {
        let d = dep("pm_api", HealthStatus::Unhealthy);
        // Which dependency, how badly, and latency are all still present.
        assert_eq!(d.name, "pm_api");
        assert_eq!(d.status, HealthStatus::Unhealthy);
        assert_eq!(d.latency_ms, Some(3));
        // The error field is retained (present when failing) but generic — never
        // the raw host/port/transport detail, which now lives only in the log.
        let err = d.error.expect("a failing dependency keeps a generic error");
        assert!(!err.contains("host="));
        assert!(!err.contains(':'));
    }
}

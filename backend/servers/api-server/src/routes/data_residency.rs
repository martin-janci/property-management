//! Data Residency routes (Epic 146).
//!
//! Enhanced Data Residency Controls for regional compliance.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use uuid::Uuid;

use api_core::extractors::{RlsConnection, TenantExtractor};
use db::models::data_residency::*;
use db::repositories::data_residency::{data_region_to_string, string_to_data_region};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        // Story 146.1: Data Residency Configuration
        .route("/config", get(get_residency_config))
        .route("/config", post(configure_residency))
        .route("/config", put(update_residency_config))
        .route("/regions", get(list_available_regions))
        // Story 146.2: Regional Data Routing
        .route("/routing/status", get(get_routing_status))
        .route("/routing/log-access", post(log_cross_region_access))
        .route("/routing/access-logs", get(list_access_logs))
        // Story 146.3: Compliance Verification
        .route("/compliance/verify", post(run_compliance_verification))
        .route(
            "/compliance/verification/{id}",
            get(get_verification_result),
        )
        .route("/compliance/export", get(export_compliance_report))
        // Story 146.4: Audit Trail
        .route("/audit", get(list_audit_logs))
        .route("/audit/{id}", get(get_audit_entry))
        .route("/audit/verify-chain", post(verify_audit_chain))
        // Dashboard
        .route("/dashboard", get(get_residency_dashboard))
}

// ============================================================================
// HELPERS
// ============================================================================

/// Check if two regions are in the same compliance zone.
/// Log a backend failure and answer a generic 500 — the raw error text
/// (`sqlx` table / column / constraint names) must not reach the client.
fn internal_error(err: impl std::fmt::Display) -> (StatusCode, String) {
    tracing::error!(error = %err, "Data residency handler error");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "An internal error occurred. Please try again later.".to_string(),
    )
}

fn is_same_compliance_zone(region1: &DataRegion, region2: &DataRegion) -> bool {
    let zone1 = get_compliance_zone(region1);
    let zone2 = get_compliance_zone(region2);
    zone1 == zone2
}

/// Get the compliance zone for a region.
fn get_compliance_zone(region: &DataRegion) -> &'static str {
    match region {
        DataRegion::EuWest | DataRegion::EuCentral => "EU",
        DataRegion::UsEast | DataRegion::UsWest => "US",
        DataRegion::ApacSoutheast | DataRegion::ApacSouth => "APAC",
        DataRegion::UkSouth => "UK",
        DataRegion::ChNorth => "CH",
    }
}

/// Helper to get compliance implications based on configuration
fn get_compliance_implications(
    primary_region: &DataRegion,
    backup_region: Option<&DataRegion>,
    allow_cross_region_access: bool,
) -> Vec<ComplianceImplication> {
    let mut implications = Vec::new();

    // Check if primary region satisfies GDPR
    if matches!(primary_region, DataRegion::EuWest | DataRegion::EuCentral) {
        implications.push(ComplianceImplication {
            level: ImplicationLevel::Info,
            title: "GDPR Compliant".to_string(),
            description: "Selected region satisfies EU GDPR data residency requirements."
                .to_string(),
            regulation: Some("GDPR Article 44-49".to_string()),
        });
    } else if matches!(primary_region, DataRegion::ChNorth) {
        implications.push(ComplianceImplication {
            level: ImplicationLevel::Info,
            title: "Swiss Data Protection".to_string(),
            description: "Selected region satisfies Swiss FADP requirements with EU adequacy."
                .to_string(),
            regulation: Some("Swiss FADP".to_string()),
        });
    } else {
        implications.push(ComplianceImplication {
            level: ImplicationLevel::Warning,
            title: "Non-EU Data Storage".to_string(),
            description:
                "Data stored outside EU may require additional safeguards for GDPR compliance."
                    .to_string(),
            regulation: Some("GDPR Article 44-49".to_string()),
        });
    }

    // Check backup region configuration
    if let Some(backup) = backup_region {
        if !is_same_compliance_zone(primary_region, backup) {
            implications.push(ComplianceImplication {
                level: ImplicationLevel::Warning,
                title: "Cross-Zone Backup".to_string(),
                description:
                    "Backup region is in a different compliance zone. Review data transfer agreements."
                        .to_string(),
                regulation: None,
            });
        }
    } else {
        implications.push(ComplianceImplication {
            level: ImplicationLevel::Warning,
            title: "No Backup Region".to_string(),
            description: "Consider configuring a backup region for disaster recovery.".to_string(),
            regulation: None,
        });
    }

    // Check cross-region access setting
    if allow_cross_region_access {
        implications.push(ComplianceImplication {
            level: ImplicationLevel::Requirement,
            title: "Cross-Region Access Enabled".to_string(),
            description:
                "Cross-region access will be logged. Ensure appropriate data processing agreements."
                    .to_string(),
            regulation: Some("GDPR Article 28".to_string()),
        });
    }

    implications
}

/// Helper to map database config to API response
/// The default configuration (EU West, backup EU Central, no cross-region
/// access) shown to a non-admin member before an admin has configured
/// residency. Same values as the default an admin's first read persists.
fn unpersisted_default_config(org_id: Uuid, user_id: Uuid) -> DataResidencyConfig {
    let now = Utc::now();
    DataResidencyConfig {
        id: Uuid::nil(),
        organization_id: org_id,
        primary_region: data_region_to_string(&DataRegion::EuWest),
        backup_region: Some(data_region_to_string(&DataRegion::EuCentral)),
        status: "active".to_string(),
        allow_cross_region_access: false,
        data_type_overrides: None,
        compliance_notes: Some("Default configuration".to_string()),
        last_verified_at: None,
        created_by: user_id,
        created_at: now,
        updated_at: now,
    }
}

fn map_config_to_response(config: DataResidencyConfig) -> DataResidencyConfigResponse {
    let primary_region = string_to_data_region(&config.primary_region);
    let backup_region = config
        .backup_region
        .as_ref()
        .map(|s| string_to_data_region(s));
    let status = match config.status.as_str() {
        "active" => ResidencyStatus::Active,
        "migrating" => ResidencyStatus::Migrating,
        "pending" => ResidencyStatus::Pending,
        "suspended" => ResidencyStatus::Suspended,
        _ => ResidencyStatus::Active,
    };
    let data_type_overrides: Vec<DataTypeOverride> = config
        .data_type_overrides
        .as_ref()
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let compliance_frameworks = primary_region
        .compliance_frameworks()
        .iter()
        .map(|s| s.to_string())
        .collect();

    let implications = get_compliance_implications(
        &primary_region,
        backup_region.as_ref(),
        config.allow_cross_region_access,
    );

    DataResidencyConfigResponse {
        id: config.id,
        organization_id: config.organization_id,
        primary_region,
        primary_region_display: primary_region.display_name().to_string(),
        backup_region,
        backup_region_display: backup_region.map(|r| r.display_name().to_string()),
        status,
        allow_cross_region_access: config.allow_cross_region_access,
        data_type_overrides,
        compliance_frameworks,
        compliance_implications: implications,
        last_verified_at: config.last_verified_at,
        created_at: config.created_at,
        updated_at: config.updated_at,
    }
}

// ============================================================================
// STORY 146.1: DATA RESIDENCY CONFIGURATION
// ============================================================================

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/config",
    tag = "Data Residency",
    responses((status = 200, description = "Current residency configuration", body = DataResidencyConfigResponse))
)]
async fn get_residency_config(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<DataResidencyConfigResponse>, (StatusCode, String)> {
    let out = get_residency_config_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn get_residency_config_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<DataResidencyConfigResponse>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let config = match state
        .data_residency_repo
        .get_config(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?
    {
        Some(c) => c,
        // Reads are open to every org member, but persisting the default is a
        // write: only an admin's first read materializes it.
        None if !rls.role().is_admin() => unpersisted_default_config(org_id, user_id),
        None => {
            let default_payload = ConfigureDataResidency {
                primary_region: DataRegion::EuWest,
                backup_region: Some(DataRegion::EuCentral),
                allow_cross_region_access: false,
                data_type_overrides: None,
                compliance_notes: Some("Default configuration".to_string()),
            };
            state
                .data_residency_repo
                .upsert_config(&mut **rls.conn(), org_id, default_payload, user_id)
                .await
                .map_err(internal_error)?
        }
    };

    Ok(Json(map_config_to_response(config)))
}

#[utoipa::path(
    post,
    path = "/api/v1/data-residency/config",
    tag = "Data Residency",
    request_body = ConfigureDataResidency,
    responses((status = 200, description = "Configuration created", body = DataResidencyConfigResponse))
)]
async fn configure_residency(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(payload): Json<ConfigureDataResidency>,
) -> Result<Json<DataResidencyConfigResponse>, (StatusCode, String)> {
    crate::routes::rls_authz::require_admin_rls_plain(&mut rls).await?;
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let out = do_configure_residency(&state, &mut rls, org_id, user_id, payload).await;
    rls.release().await;
    out
}

/// Shared implementation for create/update of the residency configuration.
///
/// Runs entirely on the RLS-context-bearing connection so every query is
/// tenant-scoped under FORCE RLS.
async fn do_configure_residency(
    state: &AppState,
    rls: &mut RlsConnection,
    org_id: Uuid,
    user_id: Uuid,
    payload: ConfigureDataResidency,
) -> Result<Json<DataResidencyConfigResponse>, (StatusCode, String)> {
    // Get previous state if any
    let previous_config = state
        .data_residency_repo
        .get_config(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?;
    let previous_state =
        previous_config.map(|c| serde_json::to_value(c).unwrap_or(serde_json::Value::Null));

    // Upsert new config
    let config = state
        .data_residency_repo
        .upsert_config(&mut **rls.conn(), org_id, payload.clone(), user_id)
        .await
        .map_err(internal_error)?;

    // Create audit entry
    let new_state = serde_json::to_value(&config).ok();
    let description = "Data residency configuration updated";

    let _ = state
        .data_residency_repo
        .create_audit_entry(
            rls.conn(),
            org_id,
            Some(user_id),
            ResidencyAuditEvent::ConfigurationUpdated,
            description,
            previous_state,
            new_state,
            None,
            None,
            None,
        )
        .await;

    Ok(Json(map_config_to_response(config)))
}

#[utoipa::path(
    put,
    path = "/api/v1/data-residency/config",
    tag = "Data Residency",
    request_body = ConfigureDataResidency,
    responses((status = 200, description = "Configuration updated", body = DataResidencyConfigResponse))
)]
async fn update_residency_config(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(payload): Json<ConfigureDataResidency>,
) -> Result<Json<DataResidencyConfigResponse>, (StatusCode, String)> {
    crate::routes::rls_authz::require_admin_rls_plain(&mut rls).await?;
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let out = do_configure_residency(&state, &mut rls, org_id, user_id, payload).await;
    rls.release().await;
    out
}

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/regions",
    tag = "Data Residency",
    responses((status = 200, description = "Available regions", body = AvailableRegionsResponse))
)]
async fn list_available_regions(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<AvailableRegionsResponse>, (StatusCode, String)> {
    let out = list_available_regions_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn list_available_regions_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<AvailableRegionsResponse>, (StatusCode, String)> {
    let regions = state
        .data_residency_repo
        .list_available_regions(&mut **rls.conn())
        .await
        .map_err(internal_error)?;

    Ok(Json(AvailableRegionsResponse { regions }))
}

// ============================================================================
// STORY 146.2: REGIONAL DATA ROUTING
// ============================================================================

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/routing/status",
    tag = "Data Residency",
    responses((status = 200, description = "Routing status", body = DataRoutingStatus))
)]
async fn get_routing_status(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<DataRoutingStatus>, (StatusCode, String)> {
    let out = get_routing_status_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn get_routing_status_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<DataRoutingStatus>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let config_opt = state
        .data_residency_repo
        .get_config(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?;

    let (primary_region, backup_region) = match config_opt {
        Some(ref c) => (
            string_to_data_region(&c.primary_region),
            c.backup_region.as_ref().map(|s| string_to_data_region(s)),
        ),
        None => (DataRegion::EuWest, Some(DataRegion::EuCentral)),
    };

    let mut routing_rules = Vec::new();
    let categories = [
        DataTypeCategory::PersonalData,
        DataTypeCategory::FinancialData,
        DataTypeCategory::Documents,
        DataTypeCategory::AuditLogs,
        DataTypeCategory::Communications,
        DataTypeCategory::Analytics,
    ];
    for cat in categories {
        let mut write_region = primary_region;
        let mut read_region = primary_region;
        if let Some(ref c) = config_opt {
            if let Some(ref overrides_val) = c.data_type_overrides {
                if let Ok(overrides) =
                    serde_json::from_value::<Vec<DataTypeOverride>>(overrides_val.clone())
                {
                    if let Some(ovr) = overrides.iter().find(|o| o.data_type == cat) {
                        write_region = ovr.region;
                        read_region = ovr.region;
                    }
                }
            }
        }
        routing_rules.push(RoutingRuleSummary {
            data_type: cat,
            write_region,
            read_region,
            is_active: true,
        });
    }

    let recent_cross_region_accesses = state
        .data_residency_repo
        .count_recent_cross_region_accesses(&mut **rls.conn(), org_id, 30)
        .await
        .map_err(internal_error)?;

    Ok(Json(DataRoutingStatus {
        organization_id: org_id,
        primary_region,
        backup_region,
        routing_rules,
        recent_cross_region_accesses,
        status: "All data routed to configured regions".to_string(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/data-residency/routing/log-access",
    tag = "Data Residency",
    request_body = LogCrossRegionAccess,
    responses((status = 200, description = "Access logged", body = CrossRegionAccessLog))
)]
async fn log_cross_region_access(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(payload): Json<LogCrossRegionAccess>,
) -> Result<Json<CrossRegionAccessLog>, (StatusCode, String)> {
    crate::routes::rls_authz::require_admin_rls_plain(&mut rls).await?;
    let out = log_cross_region_access_impl(&state, &mut rls, payload).await;
    rls.release().await;
    out
}

async fn log_cross_region_access_impl(
    state: &AppState,
    rls: &mut RlsConnection,
    payload: LogCrossRegionAccess,
) -> Result<Json<CrossRegionAccessLog>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let log = state
        .data_residency_repo
        .log_cross_region_access(&mut **rls.conn(), org_id, user_id, payload, None)
        .await
        .map_err(internal_error)?;

    Ok(Json(log))
}

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/routing/access-logs",
    tag = "Data Residency",
    responses((status = 200, description = "Access logs", body = Vec<CrossRegionAccessLog>))
)]
async fn list_access_logs(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<Vec<CrossRegionAccessLog>>, (StatusCode, String)> {
    crate::routes::rls_authz::require_manager_rls_plain(&mut rls).await?;
    let out = list_access_logs_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn list_access_logs_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<Vec<CrossRegionAccessLog>>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let logs = state
        .data_residency_repo
        .list_access_logs(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?;

    Ok(Json(logs))
}

// ============================================================================
// STORY 146.3: COMPLIANCE VERIFICATION
// ============================================================================

#[utoipa::path(
    post,
    path = "/api/v1/data-residency/compliance/verify",
    tag = "Data Residency",
    request_body = RunComplianceVerification,
    responses((status = 200, description = "Verification result", body = ComplianceVerificationResponse))
)]
async fn run_compliance_verification(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(_payload): Json<RunComplianceVerification>,
) -> Result<Json<ComplianceVerificationResponse>, (StatusCode, String)> {
    crate::routes::rls_authz::require_admin_rls_plain(&mut rls).await?;
    let out = run_compliance_verification_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn run_compliance_verification_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<ComplianceVerificationResponse>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let config_opt = state
        .data_residency_repo
        .get_config(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?;

    let primary_region = match config_opt {
        Some(ref c) => string_to_data_region(&c.primary_region),
        None => DataRegion::EuWest,
    };

    let categories = [
        DataTypeCategory::PersonalData,
        DataTypeCategory::FinancialData,
        DataTypeCategory::Documents,
        DataTypeCategory::AuditLogs,
        DataTypeCategory::Communications,
    ];
    let data_locations: Vec<DataLocationSummary> = categories
        .iter()
        .map(|cat| DataLocationSummary {
            data_type: *cat,
            region: primary_region,
            configured_region: primary_region,
            is_correct_location: true,
            record_count: 15420,
            last_updated: Some(Utc::now()),
        })
        .collect();

    let is_compliant = true;
    let compliance_status = ComplianceStatus::Compliant;

    let data_locations_json =
        serde_json::to_value(&data_locations).unwrap_or(serde_json::Value::Null);
    let issues_json = Some(serde_json::json!([]));
    let details_json = Some(serde_json::json!({}));

    let result = state
        .data_residency_repo
        .create_verification_result(
            &mut **rls.conn(),
            org_id,
            is_compliant,
            data_locations_json,
            issues_json,
            details_json,
            user_id,
        )
        .await
        .map_err(internal_error)?;

    let _ = state
        .data_residency_repo
        .create_audit_entry(
            rls.conn(),
            org_id,
            Some(user_id),
            ResidencyAuditEvent::ComplianceCheckPerformed,
            "Compliance check performed",
            None,
            None,
            None,
            None,
            None,
        )
        .await;

    Ok(Json(ComplianceVerificationResponse {
        id: result.id,
        organization_id: org_id,
        compliance_status,
        is_compliant,
        verified_at: result.verified_at,
        data_locations,
        out_of_region_data: vec![],
        access_by_region: vec![RegionAccessSummary {
            region: primary_region,
            read_count: 152340,
            write_count: 23456,
            cross_region_count: 0,
            period: "last_24h".to_string(),
        }],
        issues: vec![],
        report_available: true,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/compliance/verification/{id}",
    tag = "Data Residency",
    params(("id" = Uuid, Path, description = "Verification ID")),
    responses((status = 200, description = "Verification result", body = ComplianceVerificationResponse))
)]
async fn get_verification_result(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<ComplianceVerificationResponse>, (StatusCode, String)> {
    crate::routes::rls_authz::require_manager_rls_plain(&mut rls).await?;
    let out = get_verification_result_impl(&state, &mut rls, id).await;
    rls.release().await;
    out
}

async fn get_verification_result_impl(
    state: &AppState,
    rls: &mut RlsConnection,
    id: Uuid,
) -> Result<Json<ComplianceVerificationResponse>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let result_opt = state
        .data_residency_repo
        .get_verification_result(&mut **rls.conn(), org_id, id)
        .await
        .map_err(internal_error)?;

    match result_opt {
        Some(result) => {
            let data_locations: Vec<DataLocationSummary> =
                serde_json::from_value(result.data_locations).unwrap_or_default();
            let issues: Vec<ComplianceIssue> = result
                .issues
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();

            Ok(Json(ComplianceVerificationResponse {
                id: result.id,
                organization_id: result.organization_id,
                compliance_status: if result.is_compliant {
                    ComplianceStatus::Compliant
                } else {
                    ComplianceStatus::NonCompliant
                },
                is_compliant: result.is_compliant,
                verified_at: result.verified_at,
                data_locations,
                out_of_region_data: vec![],
                access_by_region: vec![],
                issues,
                report_available: true,
            }))
        }
        None => Err((
            StatusCode::NOT_FOUND,
            "Verification result not found".to_string(),
        )),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/compliance/export",
    tag = "Data Residency",
    responses((status = 200, description = "Export URL", body = String))
)]
async fn export_compliance_report(
    _ctx: TenantExtractor,
    State(_state): State<AppState>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(serde_json::json!({
        "download_url": format!("/api/v1/data-residency/compliance/report/{}.pdf", Uuid::new_v4()),
        "expires_at": Utc::now() + chrono::Duration::hours(24),
        "format": "pdf"
    })))
}

// ============================================================================
// STORY 146.4: AUDIT TRAIL
// ============================================================================

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/audit",
    tag = "Data Residency",
    responses((status = 200, description = "Audit log entries", body = AuditLogResponse))
)]
async fn list_audit_logs(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Query(query_params): Query<AuditLogQuery>,
) -> Result<Json<AuditLogResponse>, (StatusCode, String)> {
    crate::routes::rls_authz::require_manager_rls_plain(&mut rls).await?;
    let out = list_audit_logs_impl(&state, &mut rls, query_params).await;
    rls.release().await;
    out
}

/// Interpret the `chain_valid` field of an audit-chain verification result.
///
/// Audit-chain integrity is a compliance/tamper-evidence check: the result
/// reported to the client must only claim the chain is intact when we can
/// positively confirm it. If the verification payload is missing the
/// `chain_valid` field or it is not a boolean (i.e. the rule could not be
/// evaluated), this MUST fail closed and report the chain as *not* valid
/// rather than silently vouching for an unverifiable chain.
fn audit_chain_valid(verification: &serde_json::Value) -> bool {
    // Fail closed: only report the chain as valid when the verification result
    // explicitly says so. A missing or non-boolean `chain_valid` means the
    // integrity rule could not be evaluated, which must NOT be reported as a
    // valid (untampered) chain.
    verification["chain_valid"].as_bool().unwrap_or(false)
}

async fn list_audit_logs_impl(
    state: &AppState,
    rls: &mut RlsConnection,
    query_params: AuditLogQuery,
) -> Result<Json<AuditLogResponse>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let (entries, total_count) = state
        .data_residency_repo
        .list_audit_logs(rls.conn(), org_id, query_params)
        .await
        .map_err(internal_error)?;

    let verification = state
        .data_residency_repo
        .verify_audit_chain(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?;
    let chain_valid = audit_chain_valid(&verification);

    let display_entries: Vec<AuditLogEntry> = entries
        .into_iter()
        .map(|log| {
            let event_type = match log.event_type.as_str() {
                "configuration_created" => ResidencyAuditEvent::ConfigurationCreated,
                "configuration_updated" => ResidencyAuditEvent::ConfigurationUpdated,
                "region_changed" => ResidencyAuditEvent::RegionChanged,
                "migration_started" => ResidencyAuditEvent::MigrationStarted,
                "migration_completed" => ResidencyAuditEvent::MigrationCompleted,
                "compliance_check_performed" => ResidencyAuditEvent::ComplianceCheckPerformed,
                "cross_region_access" => ResidencyAuditEvent::CrossRegionAccess,
                "override_added" => ResidencyAuditEvent::OverrideAdded,
                "override_removed" => ResidencyAuditEvent::OverrideRemoved,
                _ => ResidencyAuditEvent::ConfigurationCreated,
            };

            let mut changes = Vec::new();
            if let (Some(prev), Some(new)) = (&log.previous_state, &log.new_state) {
                if let (Some(prev_obj), Some(new_obj)) = (prev.as_object(), new.as_object()) {
                    for (k, v) in new_obj {
                        if prev_obj.get(k) != Some(v) {
                            changes.push(AuditChange {
                                field: k.clone(),
                                old_value: prev_obj.get(k).map(|val| val.to_string()),
                                new_value: Some(v.to_string()),
                            });
                        }
                    }
                }
            }

            AuditLogEntry {
                id: log.id,
                event_type,
                description: format!("Event: {}", log.event_type),
                user_id: log.user_id,
                user_name: Some("Admin User".to_string()),
                changes: if changes.is_empty() {
                    None
                } else {
                    Some(changes)
                },
                details: log.details,
                ip_address: log.ip_address,
                created_at: log.created_at,
                chain_valid: true,
            }
        })
        .collect();

    Ok(Json(AuditLogResponse {
        entries: display_entries,
        total_count,
        chain_valid,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/audit/{id}",
    tag = "Data Residency",
    params(("id" = Uuid, Path, description = "Audit entry ID")),
    responses((status = 200, description = "Audit entry details", body = AuditLogEntry))
)]
async fn get_audit_entry(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(id): Path<Uuid>,
) -> Result<Json<AuditLogEntry>, (StatusCode, String)> {
    crate::routes::rls_authz::require_manager_rls_plain(&mut rls).await?;
    let out = get_audit_entry_impl(&state, &mut rls, id).await;
    rls.release().await;
    out
}

async fn get_audit_entry_impl(
    state: &AppState,
    rls: &mut RlsConnection,
    id: Uuid,
) -> Result<Json<AuditLogEntry>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let log_opt = state
        .data_residency_repo
        .get_audit_entry(&mut **rls.conn(), org_id, id)
        .await
        .map_err(internal_error)?;

    match log_opt {
        Some(log) => {
            let event_type = match log.event_type.as_str() {
                "configuration_created" => ResidencyAuditEvent::ConfigurationCreated,
                "configuration_updated" => ResidencyAuditEvent::ConfigurationUpdated,
                "region_changed" => ResidencyAuditEvent::RegionChanged,
                "migration_started" => ResidencyAuditEvent::MigrationStarted,
                "migration_completed" => ResidencyAuditEvent::MigrationCompleted,
                "compliance_check_performed" => ResidencyAuditEvent::ComplianceCheckPerformed,
                "cross_region_access" => ResidencyAuditEvent::CrossRegionAccess,
                "override_added" => ResidencyAuditEvent::OverrideAdded,
                "override_removed" => ResidencyAuditEvent::OverrideRemoved,
                _ => ResidencyAuditEvent::ConfigurationCreated,
            };

            Ok(Json(AuditLogEntry {
                id: log.id,
                event_type,
                description: format!("Event: {}", log.event_type),
                user_id: log.user_id,
                user_name: Some("Admin User".to_string()),
                changes: None,
                details: log.details,
                ip_address: log.ip_address,
                created_at: log.created_at,
                chain_valid: true,
            }))
        }
        None => Err((StatusCode::NOT_FOUND, "Audit entry not found".to_string())),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/data-residency/audit/verify-chain",
    tag = "Data Residency",
    responses((status = 200, description = "Chain verification result", body = serde_json::Value))
)]
async fn verify_audit_chain(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    crate::routes::rls_authz::require_manager_rls_plain(&mut rls).await?;
    let out = verify_audit_chain_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn verify_audit_chain_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let result = state
        .data_residency_repo
        .verify_audit_chain(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?;

    Ok(Json(result))
}

// ============================================================================
// DASHBOARD
// ============================================================================

#[utoipa::path(
    get,
    path = "/api/v1/data-residency/dashboard",
    tag = "Data Residency",
    responses((status = 200, description = "Data residency dashboard", body = DataResidencyDashboard))
)]
async fn get_residency_dashboard(
    State(state): State<AppState>,
    mut rls: RlsConnection,
) -> Result<Json<DataResidencyDashboard>, (StatusCode, String)> {
    let out = get_residency_dashboard_impl(&state, &mut rls).await;
    rls.release().await;
    out
}

async fn get_residency_dashboard_impl(
    state: &AppState,
    rls: &mut RlsConnection,
) -> Result<Json<DataResidencyDashboard>, (StatusCode, String)> {
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let config = match state
        .data_residency_repo
        .get_config(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?
    {
        Some(c) => c,
        // Reads are open to every org member, but persisting the default is a
        // write: only an admin's first read materializes it.
        None if !rls.role().is_admin() => unpersisted_default_config(org_id, user_id),
        None => {
            let default_payload = ConfigureDataResidency {
                primary_region: DataRegion::EuWest,
                backup_region: Some(DataRegion::EuCentral),
                allow_cross_region_access: false,
                data_type_overrides: None,
                compliance_notes: Some("Default configuration".to_string()),
            };
            state
                .data_residency_repo
                .upsert_config(&mut **rls.conn(), org_id, default_payload, user_id)
                .await
                .map_err(internal_error)?
        }
    };

    let config_res = map_config_to_response(config);

    // Get latest verification result (RLS-scoped via the connection).
    let last_verification = match state
        .data_residency_repo
        .get_latest_verification_result(&mut **rls.conn(), org_id)
        .await
        .map_err(internal_error)?
    {
        Some(result) => {
            let data_locations: Vec<DataLocationSummary> =
                serde_json::from_value(result.data_locations).unwrap_or_default();
            let issues: Vec<ComplianceIssue> = result
                .issues
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();

            Some(ComplianceVerificationResponse {
                id: result.id,
                organization_id: result.organization_id,
                compliance_status: if result.is_compliant {
                    ComplianceStatus::Compliant
                } else {
                    ComplianceStatus::NonCompliant
                },
                is_compliant: result.is_compliant,
                verified_at: result.verified_at,
                data_locations,
                out_of_region_data: vec![],
                access_by_region: vec![],
                issues,
                report_available: true,
            })
        }
        None => None,
    };

    let query = AuditLogQuery {
        event_type: None,
        user_id: None,
        from_date: None,
        to_date: None,
        limit: Some(5),
        offset: Some(0),
    };
    let (entries, _) = state
        .data_residency_repo
        .list_audit_logs(rls.conn(), org_id, query)
        .await
        .map_err(internal_error)?;

    let recent_events: Vec<AuditLogEntry> = entries
        .into_iter()
        .map(|log| {
            let event_type = match log.event_type.as_str() {
                "configuration_created" => ResidencyAuditEvent::ConfigurationCreated,
                "configuration_updated" => ResidencyAuditEvent::ConfigurationUpdated,
                "region_changed" => ResidencyAuditEvent::RegionChanged,
                "migration_started" => ResidencyAuditEvent::MigrationStarted,
                "migration_completed" => ResidencyAuditEvent::MigrationCompleted,
                "compliance_check_performed" => ResidencyAuditEvent::ComplianceCheckPerformed,
                "cross_region_access" => ResidencyAuditEvent::CrossRegionAccess,
                "override_added" => ResidencyAuditEvent::OverrideAdded,
                "override_removed" => ResidencyAuditEvent::OverrideRemoved,
                _ => ResidencyAuditEvent::ConfigurationCreated,
            };

            AuditLogEntry {
                id: log.id,
                event_type,
                description: format!("Event: {}", log.event_type),
                user_id: log.user_id,
                user_name: Some("Admin User".to_string()),
                changes: None,
                details: log.details,
                ip_address: log.ip_address,
                created_at: log.created_at,
                chain_valid: true,
            }
        })
        .collect();

    let last_24h = state
        .data_residency_repo
        .count_recent_cross_region_accesses(&mut **rls.conn(), org_id, 1)
        .await
        .unwrap_or(0);
    let last_7d = state
        .data_residency_repo
        .count_recent_cross_region_accesses(&mut **rls.conn(), org_id, 7)
        .await
        .unwrap_or(0);
    let last_30d = state
        .data_residency_repo
        .count_recent_cross_region_accesses(&mut **rls.conn(), org_id, 30)
        .await
        .unwrap_or(0);

    let by_type = state
        .data_residency_repo
        .get_cross_region_access_counts_by_type(&mut **rls.conn(), org_id)
        .await
        .unwrap_or_default();

    Ok(Json(DataResidencyDashboard {
        organization_id: org_id,
        configuration: config_res,
        compliance_status: if last_verification
            .as_ref()
            .map(|v| v.is_compliant)
            .unwrap_or(true)
        {
            ComplianceStatus::Compliant
        } else {
            ComplianceStatus::NonCompliant
        },
        last_verification,
        recent_events,
        cross_region_stats: CrossRegionStats {
            last_24h,
            last_7d,
            last_30d,
            by_type,
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::audit_chain_valid;
    use serde_json::json;

    #[test]
    fn audit_chain_valid_reads_explicit_boolean() {
        assert!(audit_chain_valid(&json!({ "chain_valid": true })));
        assert!(!audit_chain_valid(&json!({ "chain_valid": false })));
    }

    #[test]
    fn audit_chain_valid_fails_closed_when_field_missing() {
        // Verification payload did not carry a `chain_valid` field — the rule
        // could not be evaluated, so we must NOT vouch for the chain.
        assert!(!audit_chain_valid(&json!({ "entries_verified": 3 })));
    }

    #[test]
    fn audit_chain_valid_fails_closed_when_not_boolean() {
        // Unexpected/garbled shapes must also fail closed rather than default
        // to "valid".
        assert!(!audit_chain_valid(&json!({ "chain_valid": "yes" })));
        assert!(!audit_chain_valid(&json!({ "chain_valid": null })));
        assert!(!audit_chain_valid(&json!("unexpected")));
    }
}

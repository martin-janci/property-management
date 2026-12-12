//! Audit writer.
//!
//! Every `RequireCapability` extraction — successful OR denied — writes an
//! audit row. Captured fields: actor, action (capability), target, payload
//! HASH (SHA-256 hex; raw payload never persisted), ip, user agent.
//!
//! We persist to the existing `audit_logs` table (migration 00025). The
//! Phase 5 enforcement pass adds a trigger (migration 00138) that REJECTs
//! UPDATE/DELETE on `audit_logs`, so rows here are *truly* append-only.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Error as SqlxError;
use uuid::Uuid;

use crate::{AdminError, Capability};

/// Maximum width of `audit_logs.ip_address` (VARCHAR(45)) — covers IPv6.
pub const AUDIT_IP_MAX_LEN: usize = 45;

/// Truncate `value` to at most [`AUDIT_IP_MAX_LEN`] bytes on a char boundary
/// so it always fits `audit_logs.ip_address`.
pub fn truncate_audit_ip(value: &str) -> &str {
    let end = value
        .char_indices()
        .take_while(|(i, c)| i + c.len_utf8() <= AUDIT_IP_MAX_LEN)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    &value[..end]
}

/// Extract the client IP for audit logging from the `x-forwarded-for`
/// header: the first (leftmost) entry, trimmed and truncated to
/// [`AUDIT_IP_MAX_LEN`]. Writing the raw header would make the audit INSERT
/// fail ("value too long") for a comma-chained or padded header, silently
/// dropping the audit row.
///
/// Returns `None` when the header is absent, non-ASCII, or empty after
/// trimming.
pub fn client_ip_from_headers(headers: &axum::http::HeaderMap) -> Option<&str> {
    let raw = headers.get("x-forwarded-for")?.to_str().ok()?;
    let first = raw.split(',').next()?.trim();
    if first.is_empty() {
        return None;
    }
    Some(truncate_audit_ip(first))
}

/// Outcome of an audited action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    /// The action was allowed and executed.
    Allowed,
    /// The action was denied (capability missing, MFA stale, etc.). We
    /// audit denials too — leak #21 includes "noisy abuse from a stolen
    /// credential" as a thing operators must be able to *see*.
    Denied,
}

impl AuditOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            AuditOutcome::Allowed => "allowed",
            AuditOutcome::Denied => "denied",
        }
    }
}

/// What we hand back to the caller after writing a row. Useful in tests.
#[derive(Debug, Clone)]
pub struct RecordedAuditEvent {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
}

/// Trait so tests can plug a counter / collector in place of Postgres.
#[async_trait]
pub trait AuditWriter: Send + Sync {
    /// Record a capability invocation.
    ///
    /// Arguments:
    ///   * `actor_id` — the platform principal making the call.
    ///   * `capability` — what was attempted.
    ///   * `outcome` — allowed/denied.
    ///   * `target_type` / `target_id` — optional resource pointer (e.g.
    ///     `("organization", org_id)`).
    ///   * `payload` — the request body. We HASH this; we do NOT store it.
    ///     This protects against accidental PII exposure in audit reads.
    ///   * `ip` / `user_agent` — request metadata.
    #[allow(clippy::too_many_arguments)]
    async fn record(
        &self,
        actor_id: Option<Uuid>,
        capability: Capability,
        outcome: AuditOutcome,
        target_type: Option<&str>,
        target_id: Option<Uuid>,
        payload: Option<&serde_json::Value>,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<RecordedAuditEvent, AdminError>;

    /// Like [`AuditWriter::record`], plus an operator-supplied free-text
    /// `reason` (e.g. "why did you flip this flag"). Unlike the payload, the
    /// reason is stored verbatim: the operator writes it *for* the audit
    /// trail. The default implementation drops the reason, so test writers
    /// need not care.
    #[allow(clippy::too_many_arguments)]
    async fn record_with_reason(
        &self,
        actor_id: Option<Uuid>,
        capability: Capability,
        outcome: AuditOutcome,
        target_type: Option<&str>,
        target_id: Option<Uuid>,
        payload: Option<&serde_json::Value>,
        reason: Option<&str>,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<RecordedAuditEvent, AdminError> {
        let _ = reason;
        self.record(
            actor_id,
            capability,
            outcome,
            target_type,
            target_id,
            payload,
            ip,
            user_agent,
        )
        .await
    }
}

/// Maximum stored length (in chars) of an operator audit reason.
pub const AUDIT_REASON_MAX_CHARS: usize = 1000;

/// Normalise an operator audit reason: trimmed, `None` when blank, and capped
/// at [`AUDIT_REASON_MAX_CHARS`] characters.
pub fn normalize_audit_reason(reason: Option<&str>) -> Option<String> {
    let trimmed = reason?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(AUDIT_REASON_MAX_CHARS).collect())
}

/// Build the `details` JSONB stored by [`PgAuditWriter`].
fn audit_details(
    capability: Capability,
    outcome: AuditOutcome,
    payload: Option<&serde_json::Value>,
    reason: Option<&str>,
) -> serde_json::Value {
    let payload_hash = payload.map(hash_payload);
    let mut details = serde_json::json!({
        "capability": capability.as_str(),
        "outcome": outcome.as_str(),
        "payload_hash": payload_hash,
        "source": "admin_core",
    });
    if let Some(reason) = normalize_audit_reason(reason) {
        details["reason"] = serde_json::Value::String(reason);
    }
    details
}

/// SHA-256 hash a JSON payload. Returns hex.
pub fn hash_payload(payload: &serde_json::Value) -> String {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    let mut h = Sha256::new();
    h.update(&bytes);
    hex::encode(h.finalize())
}

/// Postgres-backed implementation that writes to `audit_logs`. We map the
/// Phase 5 surface (capability + outcome) onto the `audit_action` enum's
/// `resource_accessed` slot and stash the rich detail in `details` JSONB.
#[derive(Clone)]
pub struct PgAuditWriter {
    pool: db::DbPool,
}

impl PgAuditWriter {
    pub fn new(pool: db::DbPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AuditWriter for PgAuditWriter {
    async fn record(
        &self,
        actor_id: Option<Uuid>,
        capability: Capability,
        outcome: AuditOutcome,
        target_type: Option<&str>,
        target_id: Option<Uuid>,
        payload: Option<&serde_json::Value>,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<RecordedAuditEvent, AdminError> {
        self.record_with_reason(
            actor_id,
            capability,
            outcome,
            target_type,
            target_id,
            payload,
            None,
            ip,
            user_agent,
        )
        .await
    }

    async fn record_with_reason(
        &self,
        actor_id: Option<Uuid>,
        capability: Capability,
        outcome: AuditOutcome,
        target_type: Option<&str>,
        target_id: Option<Uuid>,
        payload: Option<&serde_json::Value>,
        reason: Option<&str>,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<RecordedAuditEvent, AdminError> {
        let details = audit_details(capability, outcome, payload, reason);

        // We use the existing `audit_action` enum's `resource_accessed` slot
        // because Phase 5 actions are read/write of *resources* through the
        // capability gate. The richer "what capability + outcome" detail
        // lives in the JSONB. Adding a new enum value here would conflict
        // with Phase 2 (which owns the auth-action surface).
        let row: (Uuid, DateTime<Utc>) = sqlx::query_as(
            r#"
            INSERT INTO audit_logs
                (user_id, action, resource_type, resource_id, details, ip_address, user_agent)
            VALUES ($1, 'resource_accessed'::audit_action, $2, $3, $4, $5, $6)
            RETURNING id, created_at
            "#,
        )
        .bind(actor_id)
        .bind(target_type)
        .bind(target_id)
        .bind(details)
        // Defence in depth: never let an overlong value fail the INSERT.
        .bind(ip.map(truncate_audit_ip))
        .bind(user_agent)
        .fetch_one(&self.pool)
        .await
        .map_err(|e: SqlxError| AdminError::Internal(format!("audit_writer: {}", e)))?;

        Ok(RecordedAuditEvent {
            id: row.0,
            created_at: row.1,
        })
    }
}

/// No-op audit writer for unit tests that do not care about persistence.
#[derive(Default, Clone)]
pub struct NoopAuditWriter;

#[async_trait]
impl AuditWriter for NoopAuditWriter {
    async fn record(
        &self,
        _actor_id: Option<Uuid>,
        _capability: Capability,
        _outcome: AuditOutcome,
        _target_type: Option<&str>,
        _target_id: Option<Uuid>,
        _payload: Option<&serde_json::Value>,
        _ip: Option<&str>,
        _user_agent: Option<&str>,
    ) -> Result<RecordedAuditEvent, AdminError> {
        Ok(RecordedAuditEvent {
            id: Uuid::new_v4(),
            created_at: Utc::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_hash_is_stable_and_hex() {
        let v = serde_json::json!({ "a": 1, "b": "x" });
        let h1 = hash_payload(&v);
        let h2 = hash_payload(&v);
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
        assert!(h1.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn client_ip_takes_first_hop_and_truncates() {
        let mut h = axum::http::HeaderMap::new();
        assert_eq!(client_ip_from_headers(&h), None);
        h.insert(
            "x-forwarded-for",
            "1.1.1.1, 2.2.2.2, 3.3.3.3, 4.4.4.4, 5.5.5.5, 6.6.6.6"
                .parse()
                .unwrap(),
        );
        assert_eq!(client_ip_from_headers(&h), Some("1.1.1.1"));
        let long = "a".repeat(80);
        h.insert("x-forwarded-for", long.parse().unwrap());
        assert_eq!(client_ip_from_headers(&h).unwrap().len(), AUDIT_IP_MAX_LEN);
        assert_eq!(truncate_audit_ip("::1"), "::1");
    }

    #[test]
    fn reason_is_normalised_and_stored_in_details() {
        assert_eq!(normalize_audit_reason(None), None);
        assert_eq!(normalize_audit_reason(Some("   ")), None);
        assert_eq!(
            normalize_audit_reason(Some("  rollout  ")).as_deref(),
            Some("rollout")
        );
        let long = "é".repeat(AUDIT_REASON_MAX_CHARS + 5);
        assert_eq!(
            normalize_audit_reason(Some(&long)).unwrap().chars().count(),
            AUDIT_REASON_MAX_CHARS
        );

        let d = audit_details(
            Capability::FeatureFlagsWrite,
            AuditOutcome::Allowed,
            None,
            Some(" why "),
        );
        assert_eq!(d["reason"], "why");
        let d = audit_details(
            Capability::FeatureFlagsWrite,
            AuditOutcome::Allowed,
            None,
            None,
        );
        assert!(d.get("reason").is_none());
    }

    #[test]
    fn payload_hash_differs_for_different_input() {
        let a = serde_json::json!({ "a": 1 });
        let b = serde_json::json!({ "a": 2 });
        assert_ne!(hash_payload(&a), hash_payload(&b));
    }
}

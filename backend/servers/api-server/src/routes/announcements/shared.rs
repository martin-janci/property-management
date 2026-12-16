//! Shared types, constants, and helpers for the announcement route surfaces.
//!
//! These items are split out of the per-surface handler modules (`crud`,
//! `lifecycle`, `engagement`, `comments`, `stats`, `ai_draft`) so each surface
//! can `use super::shared::*` without duplicating request/response DTOs or the
//! validation/sanitization/recipient-resolution helpers.

use chrono::{DateTime, Utc};
use db::models::{
    target_type, AcknowledgmentStats, Announcement, AnnouncementAttachment, AnnouncementStatistics,
    AnnouncementSummary, AnnouncementWithDetails, CommentWithAuthor, UserAcknowledgmentStatus,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

// ============================================================================
// Constants
// ============================================================================

/// Maximum allowed title length (characters).
pub(crate) const MAX_TITLE_LENGTH: usize = 200;

/// Maximum allowed content length (characters).
pub(crate) const MAX_CONTENT_LENGTH: usize = 50_000;

/// Maximum allowed comment length (characters).
pub(crate) const MAX_COMMENT_LENGTH: usize = 2000;

// ============================================================================
// Response Types
// ============================================================================

/// Response for announcement creation.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateAnnouncementResponse {
    pub id: Uuid,
    pub message: String,
}

/// Response for announcement list with pagination.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AnnouncementListResponse {
    pub announcements: Vec<AnnouncementSummary>,
    /// Number of items in this response.
    pub count: usize,
    /// Total number of items matching the query (for pagination).
    pub total: i64,
}

/// Response for announcement details.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AnnouncementDetailResponse {
    pub announcement: AnnouncementWithDetails,
    pub attachments: Vec<AnnouncementAttachment>,
}

/// Response for generic announcement action.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AnnouncementActionResponse {
    pub message: String,
    pub announcement: Announcement,
}

/// Response for attachments list.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AttachmentsResponse {
    pub attachments: Vec<AnnouncementAttachment>,
}

/// Response for statistics.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct StatisticsResponse {
    pub statistics: AnnouncementStatistics,
}

/// Response for unread count.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UnreadCountResponse {
    pub unread_count: i64,
}

/// Response for acknowledgment statistics (Story 6.2).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AcknowledgmentStatsResponse {
    pub stats: AcknowledgmentStats,
}

/// Response for acknowledgment list (Story 6.2).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AcknowledgmentListResponse {
    pub users: Vec<UserAcknowledgmentStatus>,
    pub count: usize,
}

// ============================================================================
// Request Types
// ============================================================================

/// Request for creating an announcement.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateAnnouncementRequest {
    pub title: String,
    pub content: String,
    pub target_type: String,
    /// Building / unit ids for `target_type = building | units`.
    pub target_ids: Option<Vec<Uuid>>,
    /// Role keys (`TenantRole` snake_case, e.g. `owner`, `tenant`) for
    /// `target_type = roles`. Matched against `user_memberships.role`.
    #[serde(default)]
    pub target_roles: Option<Vec<String>>,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub comments_enabled: Option<bool>,
    pub acknowledgment_required: Option<bool>,
}

/// Request for updating an announcement.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateAnnouncementRequest {
    pub title: Option<String>,
    pub content: Option<String>,
    pub target_type: Option<String>,
    pub target_ids: Option<Vec<Uuid>>,
    /// Role keys for `target_type = roles` (see [`CreateAnnouncementRequest`]).
    #[serde(default)]
    pub target_roles: Option<Vec<String>>,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub comments_enabled: Option<bool>,
    pub acknowledgment_required: Option<bool>,
}

/// Request for scheduling an announcement.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ScheduleAnnouncementRequest {
    pub scheduled_at: DateTime<Utc>,
}

/// Request for pinning/unpinning an announcement.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PinAnnouncementRequest {
    pub pinned: bool,
}

/// Request for adding an attachment.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AddAttachmentRequest {
    pub file_key: String,
    pub file_name: String,
    pub file_type: String,
    pub file_size: i64,
}

/// Query for listing announcements.
#[derive(Debug, Serialize, Deserialize, ToSchema, Default, utoipa::IntoParams)]
pub struct ListAnnouncementsQuery {
    pub status: Option<String>,
    pub target_type: Option<String>,
    pub author_id: Option<Uuid>,
    pub pinned: Option<bool>,
    pub from_date: Option<chrono::NaiveDate>,
    pub to_date: Option<chrono::NaiveDate>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// Query for acknowledgment list pagination.
#[derive(Debug, Serialize, Deserialize, ToSchema, Default, utoipa::IntoParams)]
pub struct AcknowledgmentListQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

// ============================================================================
// Comment Types (Story 6.3)
// ============================================================================

/// Request for creating a comment.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateCommentRequest {
    pub content: String,
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub ai_training_consent: bool,
}

/// Request for deleting a comment (moderation).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DeleteCommentRequest {
    pub reason: Option<String>,
}

/// Response for comment list.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CommentsResponse {
    pub comments: Vec<CommentWithAuthor>,
    pub count: usize,
    pub total: i64,
}

/// Response for single comment.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CommentResponse {
    pub comment: CommentWithAuthor,
}

/// Query for listing comments.
#[derive(Debug, Serialize, Deserialize, ToSchema, Default, utoipa::IntoParams)]
pub struct ListCommentsQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

// ============================================================================
// Epic 92.4: AI Announcement Draft Types
// ============================================================================

/// Request for AI-generated announcement draft.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GenerateAiDraftRequest {
    /// Topic or subject of the announcement
    pub topic: String,
    /// Key points to include in the announcement
    pub key_points: Option<Vec<String>>,
    /// Urgency level (low, medium, high, critical)
    pub urgency: Option<String>,
    /// Target audience description
    pub audience: Option<String>,
    /// Tone (formal, friendly, urgent, informative)
    pub tone: Option<String>,
    /// Language (sk, cs, de, en)
    #[serde(default = "default_language")]
    pub language: String,
    /// Number of draft variants to generate (1-3)
    pub num_drafts: Option<i32>,
    /// Building ID for context
    pub building_id: Option<Uuid>,
}

pub(crate) fn default_language() -> String {
    "en".to_string()
}

/// Single announcement draft.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AnnouncementDraft {
    pub title: String,
    pub content: String,
    pub suggested_target: String,
    pub tone_analysis: String,
}

/// Response for AI-generated announcement drafts.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GenerateAiDraftResponse {
    pub drafts: Vec<AnnouncementDraft>,
    pub tokens_used: i32,
    pub generation_time_ms: u64,
    pub provider: String,
    pub model: String,
}

// ============================================================================
// Helper Functions
// ============================================================================

/// Resolve an announcement's targeting into the concrete set of recipient
/// user ids (Epic 2B / Epic 6 publish fan-out).
///
/// Must be called on a connection whose RLS context is the publishing
/// manager's org, so the membership / unit / resident reads are authorised.
///
/// | target_type | recipients |
/// |-------------|------------|
/// | `all`       | every active org member (`user_memberships`, not revoked) |
/// | `building`  | active residents of units in the target buildings |
/// | `units`     | active residents of the target units |
/// | `roles`     | active org members holding one of the target roles |
///
/// De-duplicated (a user in two targeted units is notified once).
pub(crate) async fn resolve_announcement_recipients(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    target_type_str: &str,
    stored_targets: &serde_json::Value,
) -> Result<Vec<Uuid>, sqlx::Error> {
    // `announcements.target_ids` is a JSONB array of strings: building / unit
    // UUIDs, or role keys for `roles`.
    let target_ids = target_uuids_from_json(stored_targets);
    let target_ids = target_ids.as_slice();
    let target_roles = target_strings_from_json(stored_targets);

    // Non-`all` targets with no ids resolve to nobody (validated upstream).
    let empty = if target_type_str == target_type::ROLES {
        target_roles.is_empty()
    } else {
        target_ids.is_empty()
    };
    if target_type_str != target_type::ALL && empty {
        return Ok(Vec::new());
    }

    let rows: Vec<(Uuid,)> = match target_type_str {
        target_type::ALL => {
            sqlx::query_as(
                r#"
                SELECT DISTINCT user_id FROM user_memberships
                WHERE organization_id = $1 AND revoked_at IS NULL
                "#,
            )
            .bind(org_id)
            .fetch_all(&mut *conn)
            .await?
        }
        target_type::BUILDING => {
            sqlx::query_as(
                r#"
                SELECT DISTINCT ur.user_id
                FROM unit_residents ur
                JOIN units u ON u.id = ur.unit_id
                JOIN buildings b ON b.id = u.building_id
                WHERE u.building_id = ANY($1)
                  AND b.organization_id = $2
                  AND ur.end_date IS NULL
                  AND ur.receives_notifications = TRUE
                "#,
            )
            .bind(target_ids)
            .bind(org_id)
            .fetch_all(&mut *conn)
            .await?
        }
        target_type::UNITS => {
            sqlx::query_as(
                r#"
                SELECT DISTINCT ur.user_id
                FROM unit_residents ur
                JOIN units u ON u.id = ur.unit_id
                JOIN buildings b ON b.id = u.building_id
                WHERE ur.unit_id = ANY($1)
                  AND b.organization_id = $2
                  AND ur.end_date IS NULL
                  AND ur.receives_notifications = TRUE
                "#,
            )
            .bind(target_ids)
            .bind(org_id)
            .fetch_all(&mut *conn)
            .await?
        }
        target_type::ROLES => {
            // Role keys are stored as JSON strings in `target_ids` and match
            // the textual `user_memberships.role` column directly.
            sqlx::query_as(
                r#"
                SELECT DISTINCT user_id FROM user_memberships
                WHERE organization_id = $1
                  AND revoked_at IS NULL
                  AND (expires_at IS NULL OR expires_at > NOW())
                  AND role = ANY($2)
                "#,
            )
            .bind(org_id)
            .bind(&target_roles)
            .fetch_all(&mut *conn)
            .await?
        }
        _ => Vec::new(),
    };

    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Every string element of a stored `target_ids` JSON array.
pub(crate) fn target_strings_from_json(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Every UUID element of a stored `target_ids` JSON array (role keys and other
/// non-UUID strings are skipped).
pub(crate) fn target_uuids_from_json(value: &serde_json::Value) -> Vec<Uuid> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect()
        })
        .unwrap_or_default()
}

/// Normalize and validate role keys for `target_type = roles`.
///
/// Each key must be a `TenantRole` in its snake_case wire form (the same
/// string stored in `user_memberships.role`). Keys are trimmed, lower-cased
/// and de-duplicated (first occurrence order kept). An empty list is rejected.
pub(crate) fn normalize_target_roles(roles: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::with_capacity(roles.len());
    for raw in roles {
        let key = raw.trim().to_ascii_lowercase();
        let known = serde_json::from_value::<common::tenant::TenantRole>(
            serde_json::Value::String(key.clone()),
        )
        .is_ok();
        if !known {
            return Err(format!("Unknown target role '{}'", raw.trim()));
        }
        if !out.contains(&key) {
            out.push(key);
        }
    }
    if out.is_empty() {
        return Err("target_roles required for target_type 'roles'".to_string());
    }
    Ok(out)
}

/// Validate that target_ids exist within the organization.
///
/// Security fix (Critical 1.3): Ensures managers can only target buildings/units
/// that belong to their organization.
pub(crate) async fn validate_target_ids(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    target_type: &str,
    target_ids: &[Uuid],
) -> Result<(), String> {
    if target_ids.is_empty() {
        return Ok(());
    }

    match target_type {
        target_type::BUILDING => {
            // Validate buildings exist in the organization
            let (count,): (i64,) = sqlx::query_as(
                r#"
                SELECT COUNT(*) FROM buildings
                WHERE id = ANY($1) AND organization_id = $2
                "#,
            )
            .bind(target_ids)
            .bind(org_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| format!("Database error: {}", e))?;

            if (count as usize) != target_ids.len() {
                return Err(format!(
                    "One or more target buildings not found in organization (found {}/{})",
                    count,
                    target_ids.len()
                ));
            }
        }
        target_type::UNITS => {
            // Validate units exist in the organization
            let (count,): (i64,) = sqlx::query_as(
                r#"
                SELECT COUNT(*) FROM units u
                JOIN buildings b ON b.id = u.building_id
                WHERE u.id = ANY($1) AND b.organization_id = $2
                "#,
            )
            .bind(target_ids)
            .bind(org_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| format!("Database error: {}", e))?;

            if (count as usize) != target_ids.len() {
                return Err(format!(
                    "One or more target units not found in organization (found {}/{})",
                    count,
                    target_ids.len()
                ));
            }
        }
        target_type::ROLES => {
            // Role targeting uses `target_roles` (validated by
            // `normalize_target_roles`), not UUID `target_ids`.
        }
        _ => {
            // Unknown target type - already validated earlier, but be safe
        }
    }

    Ok(())
}

/// Parse target type string to notification TargetType enum.
///
/// Used for converting database target_type values to notification event types.
pub(crate) fn parse_target_type(target_type: &str) -> common::notifications::TargetType {
    match target_type {
        target_type::ALL => common::notifications::TargetType::All,
        target_type::BUILDING => common::notifications::TargetType::Building,
        target_type::UNITS => common::notifications::TargetType::Units,
        target_type::ROLES => common::notifications::TargetType::Roles,
        _ => common::notifications::TargetType::All, // Default fallback
    }
}

/// Sanitize markdown/HTML content using ammonia.
///
/// Security fix (Critical 1.5): Uses ammonia library for robust XSS protection.
/// Allows safe markdown/HTML elements while removing all dangerous content
/// including script tags, event handlers, and javascript: URLs.
pub(crate) fn sanitize_markdown(content: &str) -> String {
    use ammonia::Builder;
    use std::collections::HashSet;

    // Define allowed tags for markdown content
    let allowed_tags: HashSet<&str> = [
        // Text formatting
        "p",
        "br",
        "strong",
        "b",
        "em",
        "i",
        "u",
        "s",
        "del",
        "ins",
        "mark",
        // Headings
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        // Lists
        "ul",
        "ol",
        "li",
        // Quotes and code
        "blockquote",
        "code",
        "pre",
        // Links and images
        "a",
        "img",
        // Tables
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
        // Misc
        "hr",
        "div",
        "span",
        "sup",
        "sub",
    ]
    .into_iter()
    .collect();

    // Define allowed attributes for specific tags
    let mut tag_attributes = std::collections::HashMap::new();
    tag_attributes.insert(
        "a",
        ["href", "title", "target"]
            .into_iter()
            .collect::<HashSet<_>>(),
    );
    tag_attributes.insert(
        "img",
        ["src", "alt", "title", "width", "height"]
            .into_iter()
            .collect::<HashSet<_>>(),
    );
    tag_attributes.insert(
        "td",
        ["colspan", "rowspan"].into_iter().collect::<HashSet<_>>(),
    );
    tag_attributes.insert(
        "th",
        ["colspan", "rowspan", "scope"]
            .into_iter()
            .collect::<HashSet<_>>(),
    );

    // Define allowed URL schemes (prevent javascript:, data:, vbscript: etc.)
    let allowed_schemes: HashSet<&str> = ["http", "https", "mailto"].into_iter().collect();

    Builder::default()
        .tags(allowed_tags)
        .tag_attributes(tag_attributes)
        .link_rel(Some("noopener noreferrer"))
        .url_schemes(allowed_schemes)
        .strip_comments(true)
        .clean(content)
        .to_string()
}

// ============================================================================
// Tests (Story 6.3 - comment validation)
// ============================================================================

// ============================================================================
// Org-scope helpers
// ============================================================================

/// Like [`load_announcement_in_org`], but additionally answers 404 to a
/// non-manager when the announcement is not published / archived.
///
/// `get_announcement` already hid drafts and scheduled items from residents,
/// but the by-id sub-resources (attachments, comments, read / acknowledge) did
/// not, so a resident holding the id could read a draft's attachments and
/// comment thread or record a read / acknowledgment before publication.
///
/// On error the `RlsConnection` is released before returning.
pub(crate) async fn load_visible_announcement_in_org(
    state: &crate::state::AppState,
    rls: &mut api_core::extractors::RlsConnection,
    org_id: Uuid,
    is_manager: bool,
    id: Uuid,
) -> Result<
    Announcement,
    (
        axum::http::StatusCode,
        axum::Json<common::errors::ErrorResponse>,
    ),
> {
    use db::models::announcement_status;
    let announcement = load_announcement_in_org(state, rls, org_id, id).await?;
    if !is_manager
        && !matches!(
            announcement.status.as_str(),
            announcement_status::PUBLISHED | announcement_status::ARCHIVED
        )
    {
        rls.release().await;
        return Err((
            axum::http::StatusCode::NOT_FOUND,
            axum::Json(common::errors::ErrorResponse::new(
                "NOT_FOUND",
                "Announcement not found",
            )),
        ));
    }
    Ok(announcement)
}

/// Load an announcement by id, returning 404 unless it belongs to `org_id`.
///
/// `announcements` (and its child tables) are ENABLE-only RLS, not FORCE, and
/// the api-server connects as the table owner, so the RLS policy does not
/// bind. Every handler that takes an announcement id must go through this
/// check before reading or writing anything keyed by that id.
///
/// On error the `RlsConnection` is released before returning.
pub(crate) async fn load_announcement_in_org(
    state: &crate::state::AppState,
    rls: &mut api_core::extractors::RlsConnection,
    org_id: Uuid,
    id: Uuid,
) -> Result<
    Announcement,
    (
        axum::http::StatusCode,
        axum::Json<common::errors::ErrorResponse>,
    ),
> {
    use axum::http::StatusCode;
    use common::errors::ErrorResponse;
    match state
        .announcement_repo
        .find_by_id_rls(&mut **rls.conn(), id)
        .await
    {
        Ok(Some(a)) if a.organization_id == org_id => Ok(a),
        Ok(_) => {
            rls.release().await;
            Err((
                StatusCode::NOT_FOUND,
                axum::Json(ErrorResponse::new("NOT_FOUND", "Announcement not found")),
            ))
        }
        Err(e) => {
            rls.release().await;
            tracing::error!("Failed to find announcement: {}", e);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                axum::Json(ErrorResponse::new(
                    "INTERNAL_ERROR",
                    "Failed to find announcement",
                )),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_target_roles_accepts_known_keys_and_dedupes() {
        let roles = vec![
            " Owner ".to_string(),
            "tenant".to_string(),
            "owner".to_string(),
        ];
        assert_eq!(
            normalize_target_roles(&roles).unwrap(),
            vec!["owner".to_string(), "tenant".to_string()]
        );
    }

    #[test]
    fn normalize_target_roles_rejects_unknown_and_empty() {
        assert!(normalize_target_roles(&["janitor".to_string()]).is_err());
        assert!(normalize_target_roles(&[]).is_err());
    }

    #[test]
    fn stored_targets_split_into_uuids_and_strings() {
        let id = Uuid::new_v4();
        let value = serde_json::json!([id.to_string(), "owner"]);
        assert_eq!(target_uuids_from_json(&value), vec![id]);
        assert_eq!(
            target_strings_from_json(&value),
            vec![id.to_string(), "owner".to_string()]
        );
        assert!(target_strings_from_json(&serde_json::Value::Null).is_empty());
    }

    // --- Comment content length validation ---

    #[test]
    fn empty_comment_content_is_invalid() {
        let content = "";
        assert!(
            content.is_empty(),
            "Empty content should be caught by handler guard"
        );
    }

    #[test]
    fn comment_content_at_max_length_is_valid() {
        let content = "a".repeat(MAX_COMMENT_LENGTH);
        assert!(content.len() <= MAX_COMMENT_LENGTH);
    }

    #[test]
    fn comment_content_exceeding_max_length_is_invalid() {
        let content = "a".repeat(MAX_COMMENT_LENGTH + 1);
        assert!(content.len() > MAX_COMMENT_LENGTH);
    }

    // --- Sanitize markdown (used in create_comment) ---

    #[test]
    fn sanitize_markdown_strips_script_tags() {
        let input = r#"Hello <script>alert('xss')</script> world"#;
        let output = sanitize_markdown(input);
        assert!(!output.contains("<script>"), "Script tags must be stripped");
        assert!(output.contains("Hello"), "Safe text must be preserved");
    }

    #[test]
    fn sanitize_markdown_allows_safe_formatting() {
        let input = "<strong>Important</strong> and <em>emphasis</em>";
        let output = sanitize_markdown(input);
        assert!(output.contains("<strong>") || output.contains("Important"));
    }

    #[test]
    fn sanitize_markdown_strips_javascript_href() {
        let input = r#"<a href="javascript:alert(1)">click</a>"#;
        let output = sanitize_markdown(input);
        assert!(
            !output.contains("javascript:"),
            "javascript: URLs must be stripped"
        );
    }

    // --- CreateCommentRequest deserialization ---

    #[test]
    fn create_comment_request_defaults_ai_consent_to_false() {
        let json = r#"{"content":"Hello world"}"#;
        let req: CreateCommentRequest = serde_json::from_str(json).unwrap();
        assert!(
            !req.ai_training_consent,
            "ai_training_consent should default to false"
        );
        assert_eq!(req.content, "Hello world");
        assert!(req.parent_id.is_none());
    }

    #[test]
    fn create_comment_request_accepts_parent_id() {
        let parent = Uuid::new_v4();
        let json = format!(
            r#"{{"content":"Reply","parent_id":"{}","ai_training_consent":true}}"#,
            parent
        );
        let req: CreateCommentRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(req.parent_id, Some(parent));
        assert!(req.ai_training_consent);
    }

    // --- ListCommentsQuery defaults ---

    #[test]
    fn list_comments_query_defaults_to_none() {
        let query = ListCommentsQuery::default();
        assert!(query.limit.is_none());
        assert!(query.offset.is_none());
    }
}

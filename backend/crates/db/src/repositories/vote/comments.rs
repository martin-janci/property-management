//! Comment methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Comments (Story 5.4)
    // ========================================================================

    /// Add a comment to a vote.
    pub async fn add_comment(&self, data: CreateVoteComment) -> Result<VoteComment, SqlxError> {
        let comment = sqlx::query_as::<_, VoteComment>(
            r#"
            INSERT INTO vote_comments (vote_id, user_id, parent_id, content, ai_consent)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING *
            "#,
        )
        .bind(data.vote_id)
        .bind(data.user_id)
        .bind(data.parent_id)
        .bind(&data.content)
        .bind(data.ai_consent)
        .fetch_one(&self.pool)
        .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: data.vote_id,
            user_id: Some(data.user_id),
            action: audit_action::COMMENT_ADDED.to_string(),
            data: serde_json::json!({
                "comment_id": comment.id,
                "parent_id": data.parent_id,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(comment)
    }

    /// List comments for a vote.
    pub async fn list_comments(
        &self,
        vote_id: Uuid,
        include_hidden: bool,
    ) -> Result<Vec<VoteCommentWithUser>, SqlxError> {
        let hidden_filter = if include_hidden {
            ""
        } else {
            "AND c.hidden = false"
        };

        let sql = format!(
            r#"
            SELECT
                c.id, c.vote_id, c.user_id, c.parent_id, c.content, c.hidden,
                c.hidden_by, c.hidden_at, c.hidden_reason, c.ai_consent,
                c.created_at, c.updated_at,
                u.name as user_name,
                (SELECT COUNT(*) FROM vote_comments WHERE parent_id = c.id {}) as reply_count
            FROM vote_comments c
            JOIN users u ON c.user_id = u.id
            WHERE c.vote_id = $1 AND c.parent_id IS NULL {}
            ORDER BY c.created_at
            "#,
            hidden_filter, hidden_filter
        );

        let rows = sqlx::query_as::<_, CommentWithUserRow>(sqlx::AssertSqlSafe(sql))
            .bind(vote_id)
            .fetch_all(&self.pool)
            .await?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let comment = VoteComment {
                    id: row.id,
                    vote_id: row.vote_id,
                    user_id: row.user_id,
                    parent_id: row.parent_id,
                    content: row.content,
                    hidden: row.hidden,
                    hidden_by: row.hidden_by,
                    hidden_at: row.hidden_at,
                    hidden_reason: row.hidden_reason,
                    ai_consent: row.ai_consent,
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                };
                VoteCommentWithUser {
                    comment,
                    user_name: row.user_name,
                    reply_count: row.reply_count,
                }
            })
            .collect())
    }

    /// List replies to a comment.
    pub async fn list_replies(
        &self,
        parent_id: Uuid,
        include_hidden: bool,
    ) -> Result<Vec<VoteCommentWithUser>, SqlxError> {
        let hidden_filter = if include_hidden {
            ""
        } else {
            "AND c.hidden = false"
        };

        let sql = format!(
            r#"
            SELECT
                c.id, c.vote_id, c.user_id, c.parent_id, c.content, c.hidden,
                c.hidden_by, c.hidden_at, c.hidden_reason, c.ai_consent,
                c.created_at, c.updated_at,
                u.name as user_name,
                (SELECT COUNT(*) FROM vote_comments WHERE parent_id = c.id {}) as reply_count
            FROM vote_comments c
            JOIN users u ON c.user_id = u.id
            WHERE c.parent_id = $1 {}
            ORDER BY c.created_at
            "#,
            hidden_filter, hidden_filter
        );

        let rows = sqlx::query_as::<_, CommentWithUserRow>(sqlx::AssertSqlSafe(sql))
            .bind(parent_id)
            .fetch_all(&self.pool)
            .await?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let comment = VoteComment {
                    id: row.id,
                    vote_id: row.vote_id,
                    user_id: row.user_id,
                    parent_id: row.parent_id,
                    content: row.content,
                    hidden: row.hidden,
                    hidden_by: row.hidden_by,
                    hidden_at: row.hidden_at,
                    hidden_reason: row.hidden_reason,
                    ai_consent: row.ai_consent,
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                };
                VoteCommentWithUser {
                    comment,
                    user_name: row.user_name,
                    reply_count: row.reply_count,
                }
            })
            .collect())
    }

    /// Hide a comment.
    pub async fn hide_comment(
        &self,
        id: Uuid,
        hidden_by: Uuid,
        data: HideVoteComment,
    ) -> Result<VoteComment, SqlxError> {
        let comment = sqlx::query_as::<_, VoteComment>(
            r#"
            UPDATE vote_comments
            SET hidden = true, hidden_by = $2, hidden_at = NOW(), hidden_reason = $3, updated_at = NOW()
            WHERE id = $1
            RETURNING *
            "#,
        )
        .bind(id)
        .bind(hidden_by)
        .bind(&data.reason)
        .fetch_one(&self.pool)
        .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: comment.vote_id,
            user_id: Some(hidden_by),
            action: audit_action::COMMENT_HIDDEN.to_string(),
            data: serde_json::json!({
                "comment_id": id,
                "reason": data.reason,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(comment)
    }
}

//! Question methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Questions (Story 5.1)
    // ========================================================================

    /// Add a question to a vote.
    pub async fn add_question(&self, data: CreateVoteQuestion) -> Result<VoteQuestion, SqlxError> {
        let options_json = serde_json::to_value(&data.options).unwrap_or_default();
        let display_order = data.display_order.unwrap_or(0);
        let is_required = data.is_required.unwrap_or(true);

        let question = sqlx::query_as::<_, VoteQuestion>(
            r#"
            INSERT INTO vote_questions (
                vote_id, question_text, description, question_type,
                options, display_order, is_required
            )
            VALUES ($1, $2, $3, $4::vote_question_type, $5, $6, $7)
            RETURNING id, vote_id, question_text, description, question_type::text AS question_type, options, display_order, is_required, created_at, updated_at
            "#,
        )
        .bind(data.vote_id)
        .bind(&data.question_text)
        .bind(&data.description)
        .bind(&data.question_type)
        .bind(&options_json)
        .bind(display_order)
        .bind(is_required)
        .fetch_one(&self.pool)
        .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: data.vote_id,
            user_id: None,
            action: audit_action::QUESTION_ADDED.to_string(),
            data: serde_json::json!({
                "question_id": question.id,
                "question_text": data.question_text,
                "question_type": data.question_type,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(question)
    }

    /// Get questions for a vote.
    pub async fn get_questions(&self, vote_id: Uuid) -> Result<Vec<VoteQuestion>, SqlxError> {
        let questions = sqlx::query_as::<_, VoteQuestion>(
            r#"
            SELECT id, vote_id, question_text, description, question_type::text AS question_type, options, display_order, is_required, created_at, updated_at FROM vote_questions
            WHERE vote_id = $1
            ORDER BY display_order
            "#,
        )
        .bind(vote_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(questions)
    }

    /// Update a question.
    pub async fn update_question(
        &self,
        id: Uuid,
        data: UpdateVoteQuestion,
    ) -> Result<VoteQuestion, SqlxError> {
        let options_json = data
            .options
            .as_ref()
            .map(|o| serde_json::to_value(o).unwrap_or_default());

        let question = sqlx::query_as::<_, VoteQuestion>(
            r#"
            UPDATE vote_questions
            SET
                question_text = COALESCE($2, question_text),
                description = COALESCE($3, description),
                options = COALESCE($4, options),
                display_order = COALESCE($5, display_order),
                is_required = COALESCE($6, is_required),
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, vote_id, question_text, description, question_type::text AS question_type, options, display_order, is_required, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(&data.question_text)
        .bind(&data.description)
        .bind(&options_json)
        .bind(data.display_order)
        .bind(data.is_required)
        .fetch_one(&self.pool)
        .await?;

        Ok(question)
    }

    /// Delete a question.
    pub async fn delete_question(&self, id: Uuid, vote_id: Uuid) -> Result<(), SqlxError> {
        sqlx::query("DELETE FROM vote_questions WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id,
            user_id: None,
            action: audit_action::QUESTION_REMOVED.to_string(),
            data: serde_json::json!({ "question_id": id }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(())
    }
}

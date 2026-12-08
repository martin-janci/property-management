//! Workflow (publish/cancel/close) + notification methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Workflow Operations
    // ========================================================================

    /// Publish a vote (Story 5.2).
    pub async fn publish(
        &self,
        id: Uuid,
        user_id: Uuid,
        data: PublishVote,
    ) -> Result<Vote, SqlxError> {
        // Calculate eligible count
        let eligible_count = self.count_eligible_units(id).await?;

        let now = Utc::now();
        let start_at = data.start_at.unwrap_or(now);
        let new_status = if start_at <= now {
            vote_status::ACTIVE
        } else {
            vote_status::SCHEDULED
        };

        let vote = sqlx::query_as::<_, Vote>(
            r#"
            UPDATE votes
            SET
                status = $2::vote_status,
                start_at = $3,
                eligible_count = $4,
                published_by = $5,
                published_at = NOW(),
                updated_at = NOW(),
                -- A manual publish straight to `active` stamps the started
                -- watermark = NOW() (issue #2612) so the scheduler's decoupled
                -- vote-started dispatch pass (selects `active AND
                -- started_notified_at IS NULL`) does NOT re-notify it —
                -- preserving the pre-existing behaviour that manual publish did
                -- not fan out a vote-started notification. Publishing to
                -- `scheduled` leaves it NULL so activation notifies later.
                started_notified_at = CASE
                    WHEN $2::vote_status = 'active'::vote_status THEN NOW()
                    ELSE NULL
                END
            WHERE id = $1 AND status = 'draft'
            RETURNING id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(new_status)
        .bind(start_at)
        .bind(eligible_count)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: id,
            user_id: Some(user_id),
            action: audit_action::VOTE_PUBLISHED.to_string(),
            data: serde_json::json!({
                "status": new_status,
                "eligible_count": eligible_count,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(vote)
    }

    /// Cancel a vote.
    pub async fn cancel(
        &self,
        id: Uuid,
        user_id: Uuid,
        data: CancelVote,
    ) -> Result<Vote, SqlxError> {
        let vote = sqlx::query_as::<_, Vote>(
            r#"
            UPDATE votes
            SET
                status = 'cancelled',
                cancelled_by = $2,
                cancelled_at = NOW(),
                cancellation_reason = $3,
                updated_at = NOW()
            WHERE id = $1 AND status != 'closed'
            RETURNING id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(user_id)
        .bind(&data.reason)
        .fetch_one(&self.pool)
        .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: id,
            user_id: Some(user_id),
            action: audit_action::VOTE_CANCELLED.to_string(),
            data: serde_json::json!({ "reason": data.reason }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(vote)
    }

    /// Close a vote and calculate results.
    pub async fn close(&self, id: Uuid) -> Result<Vote, SqlxError> {
        // Calculate results
        let results = self.calculate_results(id).await?;
        let results_json = serde_json::to_value(&results).unwrap_or_default();

        let vote = sqlx::query_as::<_, Vote>(
            r#"
            UPDATE votes
            SET
                status = 'closed',
                participation_count = $2,
                quorum_met = $3,
                results = $4,
                results_calculated_at = NOW(),
                updated_at = NOW(),
                -- Stamp the closed watermark = NOW() (issue #2612). This is the
                -- shared close path (manager route AND the scheduler's
                -- `close_expired_votes`). A manual close is thereby suppressed
                -- from the scheduler's closed-vote dispatch pass, preserving the
                -- pre-existing behaviour that manual close did not fan out a
                -- result notification. `close_expired_votes` re-clears this to
                -- NULL for the votes IT closes so the scheduler still notifies.
                closed_notified_at = NOW()
            WHERE id = $1
            RETURNING id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(results.participation_count)
        .bind(results.quorum_met)
        .bind(&results_json)
        .fetch_one(&self.pool)
        .await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: id,
            user_id: None,
            action: audit_action::VOTE_CLOSED.to_string(),
            data: serde_json::json!({
                "participation_count": results.participation_count,
                "quorum_met": results.quorum_met,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(vote)
    }

    /// Activate scheduled votes that have reached their start time.
    pub async fn activate_scheduled_votes(&self) -> Result<Vec<Vote>, SqlxError> {
        // `started_notified_at = NULL` marks the activated vote as "needs a
        // vote-started notification" (issue #2612). Activation only flips the
        // state; the scheduler's decoupled dispatch pass resolves eligible
        // voters, notifies, and stamps the watermark only on success — so a
        // transient failure retries instead of dropping the notification.
        let votes = sqlx::query_as::<_, Vote>(
            r#"
            UPDATE votes
            SET status = 'active', updated_at = NOW(), started_notified_at = NULL
            WHERE status = 'scheduled' AND start_at <= NOW()
            RETURNING id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(votes)
    }

    /// Close expired votes.
    pub async fn close_expired_votes(&self) -> Result<Vec<Uuid>, SqlxError> {
        let expired_ids: Vec<(Uuid,)> = sqlx::query_as(
            r#"
            SELECT id FROM votes
            WHERE status = 'active' AND end_at <= NOW()
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut closed = Vec::new();
        for (id,) in expired_ids {
            self.close(id).await?;
            closed.push(id);
        }

        // `close()` (shared with the manager route) stamps `closed_notified_at`
        // = NOW() to suppress manual closes from the dispatch pass. Re-clear it
        // to NULL for the votes the SCHEDULER just closed, marking them "needs a
        // closed-vote result notification" (issue #2612). The dispatch pass then
        // notifies and re-stamps on success.
        if !closed.is_empty() {
            sqlx::query("UPDATE votes SET closed_notified_at = NULL WHERE id = ANY($1)")
                .bind(&closed)
                .execute(&self.pool)
                .await?;
        }

        Ok(closed)
    }

    /// Active votes whose vote-started notification has not yet been dispatched
    /// (`status = 'active' AND started_notified_at IS NULL`). Backs the
    /// decoupled dispatch pass (issue #2612): activation and notification are
    /// separate, so a transient failure leaves the watermark NULL and the vote
    /// is re-selected here next tick. Oldest-first so a backlog drains in order.
    pub async fn find_active_pending_started_notification(&self) -> Result<Vec<Vote>, SqlxError> {
        let votes = sqlx::query_as::<_, Vote>(
            r#"
            SELECT id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            FROM votes
            WHERE status = 'active' AND started_notified_at IS NULL
            ORDER BY start_at ASC NULLS FIRST
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(votes)
    }

    /// Stamp a vote's started-notification watermark after a successful dispatch
    /// (issue #2612). Guarded on `started_notified_at IS NULL` (idempotent).
    /// Returns rows stamped (0 or 1).
    pub async fn mark_started_notified(&self, id: Uuid) -> Result<u64, SqlxError> {
        let result =
            sqlx::query("UPDATE votes SET started_notified_at = NOW() WHERE id = $1 AND started_notified_at IS NULL")
                .bind(id)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected())
    }

    /// Ids of closed votes whose result notification has not yet been dispatched
    /// (`status = 'closed' AND closed_notified_at IS NULL`). Only votes closed
    /// by the scheduler (`close_expired_votes` cleared the watermark) qualify;
    /// manual closes keep the NOW() stamp `close()` set. Oldest-first.
    pub async fn find_closed_pending_notification(&self) -> Result<Vec<Uuid>, SqlxError> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            r#"
            SELECT id FROM votes
            WHERE status = 'closed' AND closed_notified_at IS NULL
            ORDER BY end_at ASC NULLS FIRST
            "#,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Stamp a vote's closed-notification watermark after a successful dispatch
    /// (issue #2612). Guarded on `closed_notified_at IS NULL` (idempotent).
    /// Returns rows stamped (0 or 1).
    pub async fn mark_closed_notified(&self, id: Uuid) -> Result<u64, SqlxError> {
        let result =
            sqlx::query("UPDATE votes SET closed_notified_at = NOW() WHERE id = $1 AND closed_notified_at IS NULL")
                .bind(id)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected())
    }

    /// Active votes ending within the reminder window (`days_before` days out)
    /// that have NOT already been reminded for this window.
    ///
    /// Backs `send_vote_reminders`. The scheduler ticks ~every 60s, so without
    /// the `last_reminder_at` guard every eligible vote would re-notify all
    /// non-voters on every tick for the entire reminder window (vote-reminder
    /// spam). Mirrors the payment-reminder dedup (#1790):
    /// `invoices.last_payment_reminder_at`.
    pub async fn find_votes_due_for_reminder(
        &self,
        days_before: i64,
    ) -> Result<Vec<Vote>, SqlxError> {
        sqlx::query_as::<_, Vote>(
            r#"
            SELECT id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at FROM votes
            WHERE status = 'active'
              AND end_at > NOW()
              AND end_at <= NOW() + make_interval(days => $1)
              -- Persistent dedup: at most one reminder per reminder window.
              -- The window is `days_before` long, so a stamp younger than
              -- that means this window was already reminded (a ~5-minute
              -- cooldown re-spammed non-voters every few minutes for the
              -- whole window). A stamp older than the window only happens
              -- if the deadline was extended, which re-arms the reminder.
              AND (last_reminder_at IS NULL
                   OR last_reminder_at < NOW() - make_interval(days => $1))
            "#,
        )
        .bind(days_before as i32)
        .fetch_all(&self.pool)
        .await
    }

    /// Stamp `last_reminder_at = NOW()` after a vote reminder has been
    /// dispatched, so subsequent scheduler ticks skip the vote for the rest
    /// of its reminder window. Mirrors `FinancialRepository::
    /// mark_payment_reminder_sent` and the signature-reminder stamp.
    pub async fn mark_vote_reminder_sent(&self, id: Uuid) -> Result<(), SqlxError> {
        sqlx::query("UPDATE votes SET last_reminder_at = NOW() WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

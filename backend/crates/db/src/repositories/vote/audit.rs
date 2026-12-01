//! Audit log + reporting / statistics methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Audit Log
    // ========================================================================

    /// Create an audit log entry on a caller-supplied executor.
    ///
    /// Executor-generic mirror of [`create_audit_entry`](Self::create_audit_entry)
    /// that runs the INSERT on the passed executor instead of `self.pool`. Used by
    /// the RLS ballot-cast path so the audit row is written under the same RLS
    /// session context (`app.current_org_id`) as the ballot itself (Story 5.7).
    pub async fn create_audit_entry_rls<'e, E>(
        executor: E,
        data: CreateVoteAuditLog,
    ) -> Result<VoteAuditLog, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        // Generate hash of the data
        let data_str = serde_json::to_string(&data.data).unwrap_or_default();
        let data_hash = hex::encode(Sha256::digest(data_str.as_bytes()));

        let entry = sqlx::query_as::<_, VoteAuditLog>(
            r#"
            INSERT INTO vote_audit_log (vote_id, user_id, action, data_hash, data_snapshot, ip_address, user_agent)
            VALUES ($1, $2, $3::vote_audit_action, $4, $5, $6::inet, $7)
            RETURNING id, vote_id, user_id, action::text AS action, data_hash, data_snapshot, ip_address::text AS ip_address, user_agent, created_at
            "#,
        )
        .bind(data.vote_id)
        .bind(data.user_id)
        .bind(&data.action)
        .bind(&data_hash)
        .bind(&data.data)
        .bind(&data.ip_address)
        .bind(&data.user_agent)
        .fetch_one(executor)
        .await?;

        Ok(entry)
    }

    /// Create an audit log entry.
    pub async fn create_audit_entry(
        &self,
        data: CreateVoteAuditLog,
    ) -> Result<VoteAuditLog, SqlxError> {
        // Generate hash of the data
        let data_str = serde_json::to_string(&data.data).unwrap_or_default();
        let data_hash = hex::encode(Sha256::digest(data_str.as_bytes()));

        let entry = sqlx::query_as::<_, VoteAuditLog>(
            r#"
            INSERT INTO vote_audit_log (vote_id, user_id, action, data_hash, data_snapshot, ip_address, user_agent)
            VALUES ($1, $2, $3::vote_audit_action, $4, $5, $6::inet, $7)
            RETURNING id, vote_id, user_id, action::text AS action, data_hash, data_snapshot, ip_address::text AS ip_address, user_agent, created_at
            "#,
        )
        .bind(data.vote_id)
        .bind(data.user_id)
        .bind(&data.action)
        .bind(&data_hash)
        .bind(&data.data)
        .bind(&data.ip_address)
        .bind(&data.user_agent)
        .fetch_one(&self.pool)
        .await?;

        Ok(entry)
    }

    /// Get audit log for a vote.
    pub async fn get_audit_log(&self, vote_id: Uuid) -> Result<Vec<VoteAuditLog>, SqlxError> {
        let entries = sqlx::query_as::<_, VoteAuditLog>(
            r#"
            SELECT id, vote_id, user_id, action::text AS action, data_hash, data_snapshot, ip_address::text AS ip_address, user_agent, created_at FROM vote_audit_log
            WHERE vote_id = $1
            ORDER BY created_at
            "#,
        )
        .bind(vote_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(entries)
    }

    // ========================================================================
    // PDF Report Stub (Story 5.7)
    // ========================================================================

    /// Generate PDF report data (stub).
    #[allow(deprecated)]
    pub async fn generate_report_data(
        &self,
        vote_id: Uuid,
    ) -> Result<crate::models::vote::VoteReportData, SqlxError> {
        let vote = self
            .find_by_id(vote_id)
            .await?
            .ok_or(SqlxError::RowNotFound)?;
        let questions = self.get_questions(vote_id).await?;
        let results = self.get_results(vote_id).await?;

        // Get participation details
        let participation_details = sqlx::query_as::<_, crate::models::vote::ParticipationDetail>(
            r#"
            SELECT
                u.designation as unit_designation,
                EXISTS (SELECT 1 FROM vote_responses vr WHERE vr.vote_id = $1 AND vr.unit_id = u.id) as voted,
                u.ownership_share as vote_weight
            FROM units u
            JOIN unit_residents ur ON u.id = ur.unit_id
            WHERE u.building_id = $2
              AND ur.resident_type = 'owner'
              AND ur.end_date IS NULL
            ORDER BY u.designation
            "#,
        )
        .bind(vote_id)
        .bind(vote.building_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(crate::models::vote::VoteReportData {
            vote,
            questions,
            results,
            participation_details,
            generated_at: Utc::now(),
        })
    }

    // ========================================================================
    // Statistics
    // ========================================================================

    /// Count votes by organization.
    pub async fn count_by_organization(&self, org_id: Uuid) -> Result<i64, SqlxError> {
        let count: (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM votes WHERE organization_id = $1
            "#,
        )
        .bind(org_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(count.0)
    }

    /// Count active votes by building.
    pub async fn count_active_by_building(&self, building_id: Uuid) -> Result<i64, SqlxError> {
        let count: (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM votes
            WHERE building_id = $1 AND status = 'active'
            "#,
        )
        .bind(building_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(count.0)
    }

    // ========================================================================
    // Epic 55: Reporting Analytics
    // ========================================================================

    /// Get voting participation report data (Epic 55, Story 55.2).
    pub async fn get_participation_report(
        &self,
        organization_id: Uuid,
        building_id: Option<Uuid>,
        from_date: chrono::NaiveDate,
        to_date: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::reports::VoteParticipationDetail>, SqlxError> {
        let rows = sqlx::query_as::<_, crate::models::reports::VoteParticipationDetail>(
            r#"
            SELECT
                v.id as vote_id,
                v.title,
                v.status::text as status,
                v.start_at::text as start_at,
                v.end_at::text as end_at,
                COALESCE(
                    (SELECT COUNT(DISTINCT ur.user_id) FROM unit_residents ur
                     JOIN units u ON ur.unit_id = u.id
                     WHERE u.building_id = v.building_id AND ur.is_active = true),
                    0
                )::int8 as eligible_count,
                COALESCE(
                    (SELECT COUNT(DISTINCT vr.user_id) FROM vote_responses vr WHERE vr.vote_id = v.id),
                    0
                )::int8 as response_count,
                CASE
                    WHEN (SELECT COUNT(DISTINCT ur.user_id) FROM unit_residents ur
                          JOIN units u ON ur.unit_id = u.id
                          WHERE u.building_id = v.building_id AND ur.is_active = true) > 0
                    THEN (
                        (SELECT COUNT(DISTINCT vr.user_id) FROM vote_responses vr WHERE vr.vote_id = v.id)::float8 /
                        (SELECT COUNT(DISTINCT ur.user_id) FROM unit_residents ur
                         JOIN units u ON ur.unit_id = u.id
                         WHERE u.building_id = v.building_id AND ur.is_active = true)::float8 * 100.0
                    )
                    ELSE 0.0
                END as participation_rate,
                v.quorum_percentage as quorum_required,
                CASE
                    WHEN v.quorum_percentage IS NULL THEN true
                    WHEN (SELECT COUNT(DISTINCT ur.user_id) FROM unit_residents ur
                          JOIN units u ON ur.unit_id = u.id
                          WHERE u.building_id = v.building_id AND ur.is_active = true) = 0 THEN false
                    ELSE (
                        (SELECT COUNT(DISTINCT vr.user_id) FROM vote_responses vr WHERE vr.vote_id = v.id)::float8 /
                        (SELECT COUNT(DISTINCT ur.user_id) FROM unit_residents ur
                         JOIN units u ON ur.unit_id = u.id
                         WHERE u.building_id = v.building_id AND ur.is_active = true)::float8 * 100.0
                    ) >= v.quorum_percentage
                END as quorum_reached
            FROM votes v
            WHERE v.organization_id = $1
              AND v.created_at >= $2 AND v.created_at <= $3
              AND ($4::uuid IS NULL OR v.building_id = $4)
            ORDER BY v.created_at DESC
            "#,
        )
        .bind(organization_id)
        .bind(from_date)
        .bind(to_date)
        .bind(building_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows)
    }
}

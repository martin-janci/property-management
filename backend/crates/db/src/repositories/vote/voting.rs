//! Voting + eligibility methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Voting (Story 5.3)
    // ========================================================================

    /// Cast a vote (Story 5.3).
    ///
    /// **Deprecated**: Use `cast_vote_rls` with an RLS-enabled connection instead.
    /// Note: This legacy method includes additional functionality (vote weight lookup,
    /// audit logging, participation count update) that must be handled separately
    /// when using the RLS version.
    #[deprecated(
        since = "0.2.274",
        note = "Use cast_vote_rls with RlsConnection instead"
    )]
    pub async fn cast_vote(&self, data: CastVote) -> Result<VoteReceipt, SqlxError> {
        // Generate hash for ballot integrity
        let hash_input = format!(
            "{}:{}:{}:{}:{}",
            data.vote_id,
            data.user_id,
            data.unit_id,
            serde_json::to_string(&data.answers).unwrap_or_default(),
            Utc::now().timestamp_millis()
        );
        let response_hash = hex::encode(Sha256::digest(hash_input.as_bytes()));

        // Get vote weight from unit ownership_share
        let vote_weight: (Decimal,) = sqlx::query_as(
            r#"
            SELECT COALESCE(ownership_share, 1.0) as weight
            FROM units WHERE id = $1
            "#,
        )
        .bind(data.unit_id)
        .fetch_one(&self.pool)
        .await?;

        let is_delegated = data.delegation_id.is_some();

        let response = sqlx::query_as::<_, VoteResponse>(
            r#"
            INSERT INTO vote_responses (
                vote_id, user_id, unit_id, delegation_id, is_delegated,
                answers, vote_weight, response_hash
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (vote_id, unit_id) DO UPDATE
            SET
                user_id = EXCLUDED.user_id,
                delegation_id = EXCLUDED.delegation_id,
                is_delegated = EXCLUDED.is_delegated,
                answers = EXCLUDED.answers,
                response_hash = EXCLUDED.response_hash,
                submitted_at = NOW()
            RETURNING *
            "#,
        )
        .bind(data.vote_id)
        .bind(data.user_id)
        .bind(data.unit_id)
        .bind(data.delegation_id)
        .bind(is_delegated)
        .bind(&data.answers)
        .bind(vote_weight.0)
        .bind(&response_hash)
        .fetch_one(&self.pool)
        .await?;

        // Generate confirmation number (first 8 chars of hash)
        let confirmation_number = response_hash[..8].to_uppercase();

        // Create audit log entry
        let audit_action = if is_delegated {
            audit_action::BALLOT_UPDATED
        } else {
            audit_action::BALLOT_CAST
        };

        self.create_audit_entry(CreateVoteAuditLog {
            vote_id: data.vote_id,
            user_id: Some(data.user_id),
            action: audit_action.to_string(),
            data: serde_json::json!({
                "unit_id": data.unit_id,
                "response_hash": response_hash,
                "is_delegated": is_delegated,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        // Update participation count
        self.update_participation_count(data.vote_id).await?;

        Ok(VoteReceipt {
            response_id: response.id,
            vote_id: response.vote_id,
            unit_id: response.unit_id,
            submitted_at: response.submitted_at,
            response_hash,
            confirmation_number,
        })
    }

    /// Get user's response for a vote.
    pub async fn get_user_response(
        &self,
        vote_id: Uuid,
        unit_id: Uuid,
    ) -> Result<Option<VoteResponse>, SqlxError> {
        let response = sqlx::query_as::<_, VoteResponse>(
            r#"
            SELECT * FROM vote_responses
            WHERE vote_id = $1 AND unit_id = $2
            "#,
        )
        .bind(vote_id)
        .bind(unit_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(response)
    }

    /// Check vote eligibility for a user (Story 5.3).
    #[allow(deprecated)]
    pub async fn check_eligibility(
        &self,
        vote_id: Uuid,
        user_id: Uuid,
    ) -> Result<VoteEligibility, SqlxError> {
        // Get vote details
        let vote = self
            .find_by_id(vote_id)
            .await?
            .ok_or(SqlxError::RowNotFound)?;

        // Get eligible units (owned or delegated)
        let eligible_units = sqlx::query_as::<_, EligibleUnitRow>(
            r#"
            WITH user_units AS (
                -- Owned units
                SELECT
                    u.id as unit_id,
                    u.designation as unit_designation,
                    u.ownership_share,
                    true as is_owner,
                    false as is_delegated,
                    NULL::uuid as delegation_id
                FROM units u
                JOIN unit_residents ur ON u.id = ur.unit_id
                WHERE u.building_id = $1
                  AND ur.user_id = $2
                  AND ur.resident_type = 'owner'
                  AND ur.end_date IS NULL

                UNION ALL

                -- Delegated units (if delegation allowed)
                SELECT
                    u.id as unit_id,
                    u.designation as unit_designation,
                    u.ownership_share,
                    false as is_owner,
                    true as is_delegated,
                    d.id as delegation_id
                FROM units u
                JOIN delegations d ON u.id = d.unit_id
                WHERE u.building_id = $1
                  AND d.delegate_user_id = $2
                  AND d.status = 'active'
                  AND (d.scopes && ARRAY['voting','all']::delegation_scope[])
                  AND (d.end_date IS NULL OR d.end_date >= CURRENT_DATE)
                  AND $3 = true
            )
            SELECT
                uu.unit_id,
                uu.unit_designation,
                uu.ownership_share,
                uu.is_owner,
                uu.is_delegated,
                uu.delegation_id,
                EXISTS (
                    SELECT 1 FROM vote_responses vr
                    WHERE vr.vote_id = $4 AND vr.unit_id = uu.unit_id
                ) as already_voted
            FROM user_units uu
            "#,
        )
        .bind(vote.building_id)
        .bind(user_id)
        .bind(vote.allow_delegation)
        .bind(vote_id)
        .fetch_all(&self.pool)
        .await?;

        let units: Vec<EligibleUnit> = eligible_units
            .into_iter()
            .map(|row| EligibleUnit {
                unit_id: row.unit_id,
                unit_designation: row.unit_designation,
                ownership_share: row.ownership_share,
                is_owner: row.is_owner,
                is_delegated: row.is_delegated,
                delegation_id: row.delegation_id,
                already_voted: row.already_voted,
            })
            .collect();

        let can_vote = vote.can_vote() && units.iter().any(|u| !u.already_voted);
        let reason = if !vote.can_vote() {
            Some("Vote is not currently accepting ballots".to_string())
        } else if units.is_empty() {
            Some("User is not eligible to vote in this building".to_string())
        } else if units.iter().all(|u| u.already_voted) {
            Some("All eligible units have already voted".to_string())
        } else {
            None
        };

        Ok(VoteEligibility {
            vote_id,
            user_id,
            eligible_units: units,
            can_vote,
            reason,
        })
    }

    /// Count eligible units for a vote.
    #[allow(deprecated)]
    pub(crate) async fn count_eligible_units(&self, vote_id: Uuid) -> Result<i32, SqlxError> {
        let vote = self
            .find_by_id(vote_id)
            .await?
            .ok_or(SqlxError::RowNotFound)?;

        let count: (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(DISTINCT u.id)
            FROM units u
            JOIN unit_residents ur ON u.id = ur.unit_id
            WHERE u.building_id = $1
              AND ur.resident_type = 'owner'
              AND ur.end_date IS NULL
            "#,
        )
        .bind(vote.building_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(count.0 as i32)
    }

    /// Get the user IDs of eligible owners for a building (Story 5.1).
    ///
    /// Returns the distinct owner residents of the building's units — the
    /// recipients of a `VoteStarted` notification when a vote is published.
    /// Mirrors the scheduler's eligible-users query (scheduler.rs) so immediate
    /// and scheduled publishes notify the same audience. Note this counts user
    /// IDs, not units (unlike `count_eligible_units`).
    pub async fn get_eligible_owner_user_ids(
        &self,
        building_id: Uuid,
    ) -> Result<Vec<Uuid>, SqlxError> {
        let users: Vec<(Uuid,)> = sqlx::query_as(
            r#"
            SELECT DISTINCT ur.user_id
            FROM unit_residents ur
            JOIN units u ON ur.unit_id = u.id
            WHERE u.building_id = $1
              AND ur.resident_type = 'owner'
              AND ur.end_date IS NULL
            "#,
        )
        .bind(building_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(users.into_iter().map(|(id,)| id).collect())
    }

    /// Update participation count for a vote.
    pub(crate) async fn update_participation_count(&self, vote_id: Uuid) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE votes
            SET participation_count = (
                SELECT COUNT(*) FROM vote_responses WHERE vote_id = $1
            ),
            updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(vote_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }
}

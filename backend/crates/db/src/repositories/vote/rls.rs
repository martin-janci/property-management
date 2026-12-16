//! RLS-aware methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // RLS-aware methods (recommended)
    // ========================================================================

    /// Create a new poll/vote with RLS context (Story 5.1).
    ///
    /// Use this method with an `RlsConnection` to ensure RLS policies are enforced.
    pub async fn create_poll_rls<'e, E>(
        &self,
        executor: E,
        data: CreateVote,
    ) -> Result<Vote, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        let vote = sqlx::query_as::<_, Vote>(
            r#"
            INSERT INTO votes (
                organization_id, building_id, title, description,
                start_at, end_at, quorum_type, quorum_percentage,
                allow_delegation, anonymous_voting, created_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7::quorum_type, $8, $9, $10, $11)
            RETURNING id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            "#,
        )
        .bind(data.organization_id)
        .bind(data.building_id)
        .bind(&data.title)
        .bind(&data.description)
        .bind(data.start_at)
        .bind(data.end_at)
        .bind(&data.quorum_type)
        .bind(data.quorum_percentage)
        .bind(data.allow_delegation.unwrap_or(true))
        .bind(data.anonymous_voting.unwrap_or(false))
        .bind(data.created_by)
        .fetch_one(executor)
        .await?;

        Ok(vote)
    }

    /// Find poll/vote by ID with RLS context.
    ///
    /// Use this method with an `RlsConnection` to ensure RLS policies are enforced.
    pub async fn find_poll_by_id_rls<'e, E>(
        &self,
        executor: E,
        id: Uuid,
    ) -> Result<Option<Vote>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        let vote = sqlx::query_as::<_, Vote>(
            r#"
            SELECT id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at FROM votes WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(executor)
        .await?;

        Ok(vote)
    }

    /// Find a vote by id, scoped to `organization_id` (explicit org check, not
    /// reliant on RLS). A vote from another org resolves to `None` (route 404).
    ///
    /// `organization_id` comes before the executor so callers can pass
    /// `rls.tenant_id()` and `&mut **rls.conn()` in one call.
    pub async fn find_poll_by_id_for_org<'e, E>(
        &self,
        id: Uuid,
        organization_id: Uuid,
        executor: E,
    ) -> Result<Option<Vote>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query_as::<_, Vote>(
            r#"
            SELECT id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at FROM votes WHERE id = $1 AND organization_id = $2
            "#,
        )
        .bind(id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
    }

    /// Org-scoped / RLS-aware variant of [`get_questions`](Self::get_questions).
    ///
    /// Runs on the caller's `RlsConnection` executor and folds the owning
    /// vote's `organization_id` into the query (join to `votes`), so a vote
    /// from another org yields no questions even if a handler forgets the
    /// `vote_in_org` pre-check. Replaces the pool-bypass read flagged in #3308.
    pub async fn get_questions_for_org<'e, E>(
        &self,
        vote_id: Uuid,
        organization_id: Uuid,
        executor: E,
    ) -> Result<Vec<VoteQuestion>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query_as::<_, VoteQuestion>(
            r#"
            SELECT q.id, q.vote_id, q.question_text, q.description, q.question_type::text AS question_type, q.options, q.display_order, q.is_required, q.created_at, q.updated_at
            FROM vote_questions q
            JOIN votes v ON v.id = q.vote_id
            WHERE q.vote_id = $1 AND v.organization_id = $2
            ORDER BY q.display_order
            "#,
        )
        .bind(vote_id)
        .bind(organization_id)
        .fetch_all(executor)
        .await
    }

    /// Org-scoped / RLS-aware variant of
    /// [`get_user_response`](Self::get_user_response). Folds the owning vote's
    /// `organization_id` into the query so a response under a vote from another
    /// org is never returned. See #3308.
    pub async fn get_user_response_for_org<'e, E>(
        &self,
        vote_id: Uuid,
        unit_id: Uuid,
        organization_id: Uuid,
        executor: E,
    ) -> Result<Option<VoteResponse>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query_as::<_, VoteResponse>(
            r#"
            SELECT r.* FROM vote_responses r
            JOIN votes v ON v.id = r.vote_id
            WHERE r.vote_id = $1 AND r.unit_id = $2 AND v.organization_id = $3
            "#,
        )
        .bind(vote_id)
        .bind(unit_id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
    }

    /// Org-scoped / RLS-aware variant of
    /// [`list_comments`](Self::list_comments). Folds the owning vote's
    /// `organization_id` into the query (join to `votes`). See #3308.
    pub async fn list_comments_for_org<'e, E>(
        &self,
        vote_id: Uuid,
        organization_id: Uuid,
        include_hidden: bool,
        executor: E,
    ) -> Result<Vec<VoteCommentWithUser>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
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
            JOIN votes v ON v.id = c.vote_id
            WHERE c.vote_id = $1 AND v.organization_id = $2 AND c.parent_id IS NULL {}
            ORDER BY c.created_at
            "#,
            hidden_filter, hidden_filter
        );

        let rows = sqlx::query_as::<_, CommentWithUserRow>(sqlx::AssertSqlSafe(sql))
            .bind(vote_id)
            .bind(organization_id)
            .fetch_all(executor)
            .await?;

        Ok(rows.into_iter().map(comment_row_to_with_user).collect())
    }

    /// Org-scoped / RLS-aware variant of
    /// [`list_replies`](Self::list_replies). Folds the owning vote's
    /// `organization_id` (join to `votes`) AND the parent comment's `vote_id`
    /// into the query, so a reply only surfaces when its thread belongs to the
    /// caller's vote and org. See #3308.
    pub async fn list_replies_for_org<'e, E>(
        &self,
        parent_id: Uuid,
        vote_id: Uuid,
        organization_id: Uuid,
        include_hidden: bool,
        executor: E,
    ) -> Result<Vec<VoteCommentWithUser>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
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
            JOIN votes v ON v.id = c.vote_id
            WHERE c.parent_id = $1 AND c.vote_id = $2 AND v.organization_id = $3 {}
            ORDER BY c.created_at
            "#,
            hidden_filter, hidden_filter
        );

        let rows = sqlx::query_as::<_, CommentWithUserRow>(sqlx::AssertSqlSafe(sql))
            .bind(parent_id)
            .bind(vote_id)
            .bind(organization_id)
            .fetch_all(executor)
            .await?;

        Ok(rows.into_iter().map(comment_row_to_with_user).collect())
    }

    /// Org-scoped / RLS-aware variant of
    /// [`check_eligibility`](Self::check_eligibility). Loads the vote with
    /// `find_poll_by_id_for_org` and runs the eligible-units query on the same
    /// caller connection, so the whole check is tenant-scoped (no pool bypass,
    /// no deprecated `find_by_id`). A vote from another org resolves to
    /// `RowNotFound`. See #3308.
    pub async fn check_eligibility_for_org(
        &self,
        vote_id: Uuid,
        user_id: Uuid,
        organization_id: Uuid,
        conn: &mut sqlx::PgConnection,
    ) -> Result<VoteEligibility, SqlxError> {
        let vote = self
            .find_poll_by_id_for_org(vote_id, organization_id, &mut *conn)
            .await?
            .ok_or(SqlxError::RowNotFound)?;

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
        .fetch_all(&mut *conn)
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

    /// Whether question `question_id` belongs to vote `vote_id`.
    pub async fn question_belongs_to_vote(
        &self,
        question_id: Uuid,
        vote_id: Uuid,
    ) -> Result<bool, SqlxError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM vote_questions WHERE id = $1 AND vote_id = $2)",
        )
        .bind(question_id)
        .bind(vote_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Whether comment `comment_id` belongs to vote `vote_id`.
    pub async fn comment_belongs_to_vote(
        &self,
        comment_id: Uuid,
        vote_id: Uuid,
    ) -> Result<bool, SqlxError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM vote_comments WHERE id = $1 AND vote_id = $2)",
        )
        .bind(comment_id)
        .bind(vote_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Whether `user_id` holds the voting right of unit `unit_id` for a vote on
    /// building `building_id`: the unit must be in that building and the user
    /// must be its current owner, or, when `allow_delegation` is set, an active
    /// voting delegate for it. Mirrors the unit set of `check_eligibility`.
    pub async fn user_may_vote_for_unit<'e, E>(
        &self,
        executor: E,
        building_id: Uuid,
        unit_id: Uuid,
        user_id: Uuid,
        allow_delegation: bool,
    ) -> Result<bool, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM units u
                WHERE u.id = $1
                  AND u.building_id = $2
                  AND (
                    EXISTS (
                        SELECT 1 FROM unit_residents ur
                        WHERE ur.unit_id = u.id
                          AND ur.user_id = $3
                          AND ur.resident_type = 'owner'
                          AND ur.end_date IS NULL
                    )
                    OR ($4 AND EXISTS (
                        SELECT 1 FROM delegations d
                        WHERE d.unit_id = u.id
                          AND d.delegate_user_id = $3
                          AND d.status = 'active'
                          AND (d.scopes && ARRAY['voting','all']::delegation_scope[])
                          AND d.start_date <= CURRENT_DATE
                          AND (d.end_date IS NULL OR d.end_date >= CURRENT_DATE)
                    ))
                  )
            )
            "#,
        )
        .bind(unit_id)
        .bind(building_id)
        .bind(user_id)
        .bind(allow_delegation)
        .fetch_one(executor)
        .await
    }

    /// Cast a vote with RLS context (Story 5.3).
    ///
    /// Use this method with an `RlsConnection` to ensure RLS policies are enforced.
    ///
    /// Takes a `&mut PgConnection` (rather than a generic by-value executor) so
    /// that the ballot INSERT and the immutable audit-log INSERT both run on the
    /// SAME RLS-scoped connection, keeping the tenant context (`app.current_org_id`)
    /// in scope for the `vote_audit_log` insert policy (Story 5.7).
    pub async fn cast_vote_rls(
        &self,
        executor: &mut sqlx::PgConnection,
        data: CastVote,
    ) -> Result<VoteReceipt, SqlxError> {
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

        let is_delegated = data.delegation_id.is_some();

        // Whether this unit already has a ballot on this vote decides the audit
        // action below: the upsert replaces an existing ballot, and that must be
        // logged as `ballot_updated`. (The action used to be derived from
        // `is_delegated`, so a first delegated ballot was logged as an update
        // and an owner changing their ballot as a fresh cast.)
        let already_voted: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM vote_responses WHERE vote_id = $1 AND unit_id = $2)",
        )
        .bind(data.vote_id)
        .bind(data.unit_id)
        .fetch_one(&mut *executor)
        .await?;

        // Fold the ownership-weight lookup into the INSERT as a scalar subquery so
        // the stored vote_weight reflects the unit's ownership_share (Story 5.2),
        // mirroring the legacy `COALESCE(ownership_share, 1.0)` semantics. The
        // subquery degrades safely to 1.0 if the units row is not visible/found.
        let response = sqlx::query_as::<_, VoteResponse>(
            r#"
            INSERT INTO vote_responses (
                vote_id, user_id, unit_id, delegation_id, is_delegated,
                answers, vote_weight, response_hash
            )
            VALUES (
                $1, $2, $3, $4, $5, $6,
                COALESCE((SELECT ownership_share FROM units WHERE id = $3), 1.0),
                $7
            )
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
        .bind(&response_hash)
        .fetch_one(&mut *executor)
        .await?;

        // Write the immutable audit entry on the SAME RLS executor (Story 5.7).
        let audit_action = if already_voted {
            audit_action::BALLOT_UPDATED
        } else {
            audit_action::BALLOT_CAST
        };

        Self::create_audit_entry_rls(
            &mut *executor,
            CreateVoteAuditLog {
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
            },
        )
        .await?;

        // The RLS executor borrow has ended; recompute participation_count on the
        // pool so the live quorum/participation indicator reflects this ballot
        // while the vote is still active (Story 5.6).
        self.update_participation_count(data.vote_id).await?;

        // Generate confirmation number (first 8 chars of hash)
        let confirmation_number = response_hash[..8].to_uppercase();

        Ok(VoteReceipt {
            response_id: response.id,
            vote_id: response.vote_id,
            unit_id: response.unit_id,
            submitted_at: response.submitted_at,
            response_hash,
            confirmation_number,
        })
    }

    /// Get poll results with RLS context (Story 5.5).
    ///
    /// Use this method with an `RlsConnection` to ensure RLS policies are enforced.
    pub async fn get_poll_results_rls<'e, E>(
        &self,
        executor: E,
        vote_id: Uuid,
    ) -> Result<Option<VoteResults>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        // Get vote from RLS context
        let vote = sqlx::query_as::<_, Vote>(
            r#"
            SELECT id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at FROM votes WHERE id = $1
            "#,
        )
        .bind(vote_id)
        .fetch_optional(executor)
        .await?;

        match vote {
            Some(v) if v.is_closed() => {
                // Return cached results
                let results: VoteResults =
                    serde_json::from_value(v.results).unwrap_or(VoteResults {
                        vote_id,
                        participation_count: v.participation_count.unwrap_or(0),
                        eligible_count: v.eligible_count.unwrap_or(0),
                        participation_rate: 0.0,
                        quorum_met: v.quorum_met.unwrap_or(false),
                        questions: Vec::new(),
                        calculated_at: v.results_calculated_at.unwrap_or_else(Utc::now),
                    });
                Ok(Some(results))
            }
            Some(v) => {
                // Vote not closed yet - compute live tallies so an active-vote
                // results dashboard sees real participation/per-question data
                // (Story 5.6). Uses compute_results (no audit write) on self.pool,
                // reusing the already-loaded vote row. RLS scoping for this branch
                // relies on route-level authorization (the RLS executor only gated
                // the initial vote lookup above).
                let results = self.compute_results(&v).await?;
                Ok(Some(results))
            }
            None => Ok(None),
        }
    }

    /// List polls by building with RLS context.
    ///
    /// Use this method with an `RlsConnection` to ensure RLS policies are enforced.
    pub async fn list_polls_by_building_rls<'e, E>(
        &self,
        executor: E,
        building_id: Uuid,
        organization_id: Uuid,
    ) -> Result<Vec<VoteSummary>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        let votes = sqlx::query_as::<_, VoteSummary>(
            r#"
            SELECT id, building_id, title, status::text as status, end_at,
                   quorum_type::text as quorum_type, participation_count, eligible_count, quorum_met,
                   (SELECT COUNT(*) FROM vote_questions vq WHERE vq.vote_id = votes.id) AS question_count
            FROM votes
            WHERE building_id = $1 AND organization_id = $2
            ORDER BY created_at DESC
            "#,
        )
        .bind(building_id)
        .bind(organization_id)
        .fetch_all(executor)
        .await?;

        Ok(votes)
    }
}

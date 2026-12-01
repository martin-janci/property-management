//! Vote CRUD + legacy pool-based methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Legacy methods (use pool directly - migrate to RLS versions)
    // ========================================================================

    // ========================================================================
    // Vote CRUD
    // ========================================================================

    /// Create a new vote (Story 5.1).
    ///
    /// **Deprecated**: Use `create_poll_rls` with an RLS-enabled connection instead.
    #[deprecated(
        since = "0.2.274",
        note = "Use create_poll_rls with RlsConnection instead"
    )]
    pub async fn create(&self, data: CreateVote) -> Result<Vote, SqlxError> {
        // Save fields needed for audit log before moving data into create_poll_rls
        let created_by = data.created_by;
        let title = data.title.clone();
        let quorum_type = data.quorum_type.clone();

        // The vote row and its audit entry must be created atomically: a
        // failure writing the audit entry must roll back the vote so no
        // orphaned `votes` row is left behind (see the non-atomic-orphan
        // code-review finding). Run both inside one transaction.
        let mut tx = self.pool.begin().await?;

        let vote = self.create_poll_rls(&mut *tx, data).await?;

        Self::create_audit_entry_rls(
            &mut *tx,
            CreateVoteAuditLog {
                vote_id: vote.id,
                user_id: Some(created_by),
                action: audit_action::VOTE_CREATED.to_string(),
                data: serde_json::json!({
                    "title": title,
                    "quorum_type": quorum_type,
                }),
                ip_address: None,
                user_agent: None,
            },
        )
        .await?;

        tx.commit().await?;

        Ok(vote)
    }

    /// Create a new vote (Story 5.1) - non-deprecated version for internal use.
    pub async fn create_vote(&self, data: CreateVote) -> Result<Vote, SqlxError> {
        // The vote row and its audit entry must be created atomically: a
        // failure writing the audit entry must roll back the vote so no
        // orphaned `votes` row is left behind (see the non-atomic-orphan
        // code-review finding). Run both inside one transaction.
        let mut tx = self.pool.begin().await?;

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
        .fetch_one(&mut *tx)
        .await?;

        // Create audit log entry on the same transaction.
        Self::create_audit_entry_rls(
            &mut *tx,
            CreateVoteAuditLog {
                vote_id: vote.id,
                user_id: Some(data.created_by),
                action: audit_action::VOTE_CREATED.to_string(),
                data: serde_json::json!({
                    "title": data.title,
                    "quorum_type": data.quorum_type,
                }),
                ip_address: None,
                user_agent: None,
            },
        )
        .await?;

        tx.commit().await?;

        Ok(vote)
    }

    /// Find vote by ID.
    ///
    /// **Deprecated**: Use `find_poll_by_id_rls` with an RLS-enabled connection instead.
    #[deprecated(
        since = "0.2.274",
        note = "Use find_poll_by_id_rls with RlsConnection instead"
    )]
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<Vote>, SqlxError> {
        self.find_poll_by_id_rls(&self.pool, id).await
    }

    /// Find vote with full details.
    pub async fn find_by_id_with_details(
        &self,
        id: Uuid,
    ) -> Result<Option<VoteWithDetails>, SqlxError> {
        let result = sqlx::query_as::<_, VoteDetailsRow>(
            r#"
            SELECT
                v.id, v.organization_id, v.building_id, v.title, v.description,
                v.start_at, v.end_at, v.status::text as status, v.quorum_type::text as quorum_type,
                v.quorum_percentage, v.allow_delegation, v.anonymous_voting,
                v.participation_count, v.eligible_count, v.quorum_met,
                v.results, v.results_calculated_at, v.created_by, v.published_by,
                v.published_at, v.cancelled_by, v.cancelled_at, v.cancellation_reason,
                v.created_at, v.updated_at,
                COALESCE(b.name, b.street) as building_name,
                u.name as created_by_name,
                (SELECT COUNT(*) FROM vote_questions WHERE vote_id = v.id) as question_count,
                (SELECT COUNT(*) FROM vote_responses WHERE vote_id = v.id) as response_count,
                (SELECT COUNT(*) FROM vote_comments WHERE vote_id = v.id AND hidden = false) as comment_count
            FROM votes v
            JOIN buildings b ON v.building_id = b.id
            JOIN users u ON v.created_by = u.id
            WHERE v.id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        let result = result.map(|row| {
            let vote = Vote {
                id: row.id,
                organization_id: row.organization_id,
                building_id: row.building_id,
                title: row.title,
                description: row.description,
                start_at: row.start_at,
                end_at: row.end_at,
                status: row.status,
                quorum_type: row.quorum_type,
                quorum_percentage: row.quorum_percentage,
                allow_delegation: row.allow_delegation,
                anonymous_voting: row.anonymous_voting,
                participation_count: row.participation_count,
                eligible_count: row.eligible_count,
                quorum_met: row.quorum_met,
                results: row.results,
                results_calculated_at: row.results_calculated_at,
                created_by: row.created_by,
                published_by: row.published_by,
                published_at: row.published_at,
                cancelled_by: row.cancelled_by,
                cancelled_at: row.cancelled_at,
                cancellation_reason: row.cancellation_reason,
                created_at: row.created_at,
                updated_at: row.updated_at,
            };
            VoteWithDetails {
                vote,
                building_name: row.building_name,
                created_by_name: row.created_by_name,
                question_count: row.question_count,
                response_count: row.response_count,
                comment_count: row.comment_count,
                questions: Vec::new(),
            }
        });

        self.attach_questions(result).await
    }

    /// Find vote with full details, scoped to a single organization.
    ///
    /// `find_by_id_with_details` looks votes up by primary key alone, which
    /// lets a caller in org A read a vote that belongs to org B (cross-tenant
    /// IDOR). This variant adds `AND v.organization_id = $2` so a vote from a
    /// different tenant resolves to `None` (the route maps that to 404).
    pub async fn find_by_id_with_details_for_org(
        &self,
        id: Uuid,
        organization_id: Uuid,
    ) -> Result<Option<VoteWithDetails>, SqlxError> {
        let result = sqlx::query_as::<_, VoteDetailsRow>(
            r#"
            SELECT
                v.id, v.organization_id, v.building_id, v.title, v.description,
                v.start_at, v.end_at, v.status::text as status, v.quorum_type::text as quorum_type,
                v.quorum_percentage, v.allow_delegation, v.anonymous_voting,
                v.participation_count, v.eligible_count, v.quorum_met,
                v.results, v.results_calculated_at, v.created_by, v.published_by,
                v.published_at, v.cancelled_by, v.cancelled_at, v.cancellation_reason,
                v.created_at, v.updated_at,
                COALESCE(b.name, b.street) as building_name,
                u.name as created_by_name,
                (SELECT COUNT(*) FROM vote_questions WHERE vote_id = v.id) as question_count,
                (SELECT COUNT(*) FROM vote_responses WHERE vote_id = v.id) as response_count,
                (SELECT COUNT(*) FROM vote_comments WHERE vote_id = v.id AND hidden = false) as comment_count
            FROM votes v
            JOIN buildings b ON v.building_id = b.id
            JOIN users u ON v.created_by = u.id
            WHERE v.id = $1 AND v.organization_id = $2
            "#,
        )
        .bind(id)
        .bind(organization_id)
        .fetch_optional(&self.pool)
        .await?;

        let result = result.map(|row| {
            let vote = Vote {
                id: row.id,
                organization_id: row.organization_id,
                building_id: row.building_id,
                title: row.title,
                description: row.description,
                start_at: row.start_at,
                end_at: row.end_at,
                status: row.status,
                quorum_type: row.quorum_type,
                quorum_percentage: row.quorum_percentage,
                allow_delegation: row.allow_delegation,
                anonymous_voting: row.anonymous_voting,
                participation_count: row.participation_count,
                eligible_count: row.eligible_count,
                quorum_met: row.quorum_met,
                results: row.results,
                results_calculated_at: row.results_calculated_at,
                created_by: row.created_by,
                published_by: row.published_by,
                published_at: row.published_at,
                cancelled_by: row.cancelled_by,
                cancelled_at: row.cancelled_at,
                cancellation_reason: row.cancellation_reason,
                created_at: row.created_at,
                updated_at: row.updated_at,
            };
            VoteWithDetails {
                vote,
                building_name: row.building_name,
                created_by_name: row.created_by_name,
                question_count: row.question_count,
                response_count: row.response_count,
                comment_count: row.comment_count,
                questions: Vec::new(),
            }
        });

        self.attach_questions(result).await
    }

    /// Fill `questions` on a fetched vote detail (no-op for `None`).
    async fn attach_questions(
        &self,
        details: Option<VoteWithDetails>,
    ) -> Result<Option<VoteWithDetails>, SqlxError> {
        match details {
            Some(mut d) => {
                d.questions = self.get_questions(d.vote.id).await?;
                Ok(Some(d))
            }
            None => Ok(None),
        }
    }

    /// List votes with filters.
    pub async fn list(
        &self,
        org_id: Uuid,
        query: VoteListQuery,
    ) -> Result<Vec<VoteSummary>, SqlxError> {
        let limit = query.limit.unwrap_or(50).min(100);
        let offset = query.offset.unwrap_or(0);

        // Build dynamic WHERE clause
        let mut conditions = vec!["organization_id = $1".to_string()];
        let mut param_idx = 2;

        if query.building_id.is_some() {
            conditions.push(format!("building_id = ${}", param_idx));
            param_idx += 1;
        }
        if query.status.is_some() {
            conditions.push(format!("status = ANY(${}::vote_status[])", param_idx));
            param_idx += 1;
        }
        if query.created_by.is_some() {
            conditions.push(format!("created_by = ${}", param_idx));
            param_idx += 1;
        }
        if query.from_date.is_some() {
            conditions.push(format!("end_at >= ${}", param_idx));
            param_idx += 1;
        }
        if query.to_date.is_some() {
            conditions.push(format!("end_at <= ${}", param_idx));
        }

        let where_clause = conditions.join(" AND ");

        let sql = format!(
            r#"
            SELECT id, building_id, title, status::text as status, end_at,
                   quorum_type::text as quorum_type, participation_count, eligible_count, quorum_met,
                   (SELECT COUNT(*) FROM vote_questions vq WHERE vq.vote_id = votes.id) AS question_count
            FROM votes
            WHERE {}
            ORDER BY created_at DESC
            LIMIT {} OFFSET {}
            "#,
            where_clause, limit, offset
        );

        let mut query_builder =
            sqlx::query_as::<_, VoteSummary>(sqlx::AssertSqlSafe(sql)).bind(org_id);

        if let Some(building_id) = query.building_id {
            query_builder = query_builder.bind(building_id);
        }
        if let Some(ref status) = query.status {
            query_builder = query_builder.bind(status);
        }
        if let Some(created_by) = query.created_by {
            query_builder = query_builder.bind(created_by);
        }
        if let Some(from_date) = query.from_date {
            query_builder = query_builder.bind(from_date);
        }
        if let Some(to_date) = query.to_date {
            query_builder = query_builder.bind(to_date);
        }

        let votes = query_builder.fetch_all(&self.pool).await?;
        Ok(votes)
    }

    /// List active votes for a building.
    ///
    /// **Deprecated**: Use `list_polls_by_building_rls` with an RLS-enabled connection instead.
    /// Note: This method only returns active votes. The RLS version returns all votes;
    /// filter by status as needed.
    #[deprecated(
        since = "0.2.274",
        note = "Use list_polls_by_building_rls with RlsConnection instead"
    )]
    pub async fn list_active_by_building(
        &self,
        building_id: Uuid,
    ) -> Result<Vec<VoteSummary>, SqlxError> {
        let votes = sqlx::query_as::<_, VoteSummary>(
            r#"
            SELECT id, building_id, title, status::text as status, end_at,
                   quorum_type::text as quorum_type, participation_count, eligible_count, quorum_met,
                   (SELECT COUNT(*) FROM vote_questions vq WHERE vq.vote_id = votes.id) AS question_count
            FROM votes
            WHERE building_id = $1 AND status = 'active'
            ORDER BY end_at ASC
            "#,
        )
        .bind(building_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(votes)
    }

    /// Update vote details (draft only), scoped to `organization_id`.
    ///
    /// Org-scoped / RLS-aware variant of the former pool-bypass `update`: folds
    /// the owning org into the `WHERE` clause and runs on the caller's executor
    /// (pass `&mut **rls.conn()`), so a vote belonging to another org matches
    /// zero rows and resolves to `None` (route 404). The write is tenant-scoped
    /// on its own — not merely gated by a preceding org-scoped read — so a
    /// refactor that removes or reorders that read gate can no longer turn this
    /// into a cross-tenant write.
    ///
    /// `organization_id` precedes the executor so callers can pass
    /// `rls.tenant_id()` and `&mut **rls.conn()` in one call, mirroring
    /// [`find_poll_by_id_for_org`](Self::find_poll_by_id_for_org).
    pub async fn update_for_org<'e, E>(
        &self,
        id: Uuid,
        organization_id: Uuid,
        data: UpdateVote,
        executor: E,
    ) -> Result<Option<Vote>, SqlxError>
    where
        E: Executor<'e, Database = Postgres>,
    {
        let vote = sqlx::query_as::<_, Vote>(
            r#"
            UPDATE votes
            SET
                title = COALESCE($3, title),
                description = COALESCE($4, description),
                start_at = COALESCE($5, start_at),
                end_at = COALESCE($6, end_at),
                quorum_type = COALESCE($7::quorum_type, quorum_type),
                quorum_percentage = COALESCE($8, quorum_percentage),
                allow_delegation = COALESCE($9, allow_delegation),
                anonymous_voting = COALESCE($10, anonymous_voting),
                updated_at = NOW()
            WHERE id = $1 AND organization_id = $2 AND status = 'draft'
            RETURNING id, organization_id, building_id, title, description, start_at, end_at, status::text AS status, quorum_type::text AS quorum_type, quorum_percentage, allow_delegation, anonymous_voting, participation_count, eligible_count, quorum_met, results, results_calculated_at, created_by, published_by, published_at, cancelled_by, cancelled_at, cancellation_reason, created_at, updated_at
            "#,
        )
        .bind(id)
        .bind(organization_id)
        .bind(&data.title)
        .bind(&data.description)
        .bind(data.start_at)
        .bind(data.end_at)
        .bind(&data.quorum_type)
        .bind(data.quorum_percentage)
        .bind(data.allow_delegation)
        .bind(data.anonymous_voting)
        .fetch_optional(executor)
        .await?;

        Ok(vote)
    }

    /// Delete vote (only in draft status).
    pub async fn delete(&self, id: Uuid) -> Result<(), SqlxError> {
        sqlx::query("DELETE FROM votes WHERE id = $1 AND status = 'draft'")
            .bind(id)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}

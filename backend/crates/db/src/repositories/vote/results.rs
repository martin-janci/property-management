//! Results computation methods for [`VoteRepository`].
//!
//! Behaviour-preserving split of the former monolithic `vote.rs`;
//! see the module docs in `mod.rs`.

use super::*;

impl VoteRepository {
    // ========================================================================
    // Results (Story 5.5)
    // ========================================================================

    /// Compute live tallies for a vote WITHOUT writing an audit entry.
    ///
    /// Pure read path shared by [`calculate_results`](Self::calculate_results)
    /// (which appends a `RESULTS_CALCULATED` audit entry afterwards) and the
    /// active-vote arm of [`get_poll_results_rls`](Self::get_poll_results_rls)
    /// (a read that must NOT spam the audit log on every dashboard poll).
    ///
    /// Queries `self.pool`, not the RLS executor, so callers must enforce
    /// route-level authorization before exposing the results (Story 5.6).
    pub(crate) async fn compute_results(&self, vote: &Vote) -> Result<VoteResults, SqlxError> {
        let vote_id = vote.id;
        let questions = self.get_questions(vote_id).await?;

        // Get all responses
        let responses = sqlx::query_as::<_, VoteResponse>(
            r#"
            SELECT * FROM vote_responses WHERE vote_id = $1
            "#,
        )
        .bind(vote_id)
        .fetch_all(&self.pool)
        .await?;

        let participation_count = responses.len() as i32;
        let eligible_count = vote.eligible_count.unwrap_or(0);
        let participation_rate = if eligible_count > 0 {
            (participation_count as f64 / eligible_count as f64) * 100.0
        } else {
            0.0
        };

        // Calculate quorum
        let quorum_met = self.check_quorum(vote, participation_count, eligible_count);

        // Calculate results for each question
        let mut question_results = Vec::new();

        for question in questions {
            let result = self
                .calculate_question_result(&question, &responses)
                .await?;
            question_results.push(result);
        }

        Ok(VoteResults {
            vote_id,
            participation_count,
            eligible_count,
            participation_rate,
            quorum_met,
            questions: question_results,
            calculated_at: Utc::now(),
        })
    }

    /// Calculate results for a vote.
    #[allow(deprecated)]
    pub async fn calculate_results(&self, vote_id: Uuid) -> Result<VoteResults, SqlxError> {
        let vote = self
            .find_by_id(vote_id)
            .await?
            .ok_or(SqlxError::RowNotFound)?;

        let results = self.compute_results(&vote).await?;

        // Create audit log entry
        self.create_audit_entry(CreateVoteAuditLog {
            vote_id,
            user_id: None,
            action: audit_action::RESULTS_CALCULATED.to_string(),
            data: serde_json::json!({
                "participation_count": results.participation_count,
                "participation_rate": results.participation_rate,
                "quorum_met": results.quorum_met,
            }),
            ip_address: None,
            user_agent: None,
        })
        .await?;

        Ok(results)
    }

    /// Check if quorum is met.
    fn check_quorum(&self, vote: &Vote, participation: i32, eligible: i32) -> bool {
        if eligible == 0 {
            return false;
        }

        let participation_rate = (participation as f64 / eligible as f64) * 100.0;
        let required_percentage = vote.quorum_percentage.unwrap_or(50) as f64;

        participation_rate >= required_percentage
    }

    /// Calculate result for a single question.
    async fn calculate_question_result(
        &self,
        question: &VoteQuestion,
        responses: &[VoteResponse],
    ) -> Result<QuestionResult, SqlxError> {
        let options: Vec<crate::models::vote::QuestionOption> =
            serde_json::from_value(question.options.clone()).unwrap_or_default();

        let mut option_results: Vec<OptionResult> = options
            .iter()
            .map(|opt| OptionResult {
                option_id: opt.id,
                option_text: opt.text.clone(),
                count: 0,
                weighted_count: 0.0,
                percentage: 0.0,
            })
            .collect();

        let mut total_votes = 0;
        let mut weighted_total = 0.0;

        // Count votes based on question type
        for response in responses {
            if let Some(answer) = response.answers.get(question.id.to_string()) {
                let weight: f64 = response.vote_weight.try_into().unwrap_or(1.0);

                match question.question_type.as_str() {
                    "yes_no" => {
                        // Answer is true/false, map to Yes/No options
                        if let Some(is_yes) = answer.as_bool() {
                            let idx = if is_yes { 0 } else { 1 };
                            if idx < option_results.len() {
                                option_results[idx].count += 1;
                                option_results[idx].weighted_count += weight;
                            }
                        }
                        total_votes += 1;
                        weighted_total += weight;
                    }
                    "single_choice" => {
                        // Answer is option_id
                        if let Some(option_id) = answer.as_str() {
                            if let Ok(opt_uuid) = Uuid::parse_str(option_id) {
                                for opt_result in option_results.iter_mut() {
                                    if opt_result.option_id == opt_uuid {
                                        opt_result.count += 1;
                                        opt_result.weighted_count += weight;
                                        break;
                                    }
                                }
                            }
                        }
                        total_votes += 1;
                        weighted_total += weight;
                    }
                    "multiple_choice" => {
                        // Answer is array of option_ids
                        if let Some(selected) = answer.as_array() {
                            for sel in selected {
                                if let Some(option_id) = sel.as_str() {
                                    if let Ok(opt_uuid) = Uuid::parse_str(option_id) {
                                        for opt_result in option_results.iter_mut() {
                                            if opt_result.option_id == opt_uuid {
                                                opt_result.count += 1;
                                                opt_result.weighted_count += weight;
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        total_votes += 1;
                        weighted_total += weight;
                    }
                    "ranked" => {
                        // Ranked choice - apply weight based on rank position
                        if let Some(ranked) = answer.as_array() {
                            let num_options = ranked.len();
                            for (rank, sel) in ranked.iter().enumerate() {
                                if let Some(option_id) = sel.as_str() {
                                    if let Ok(opt_uuid) = Uuid::parse_str(option_id) {
                                        // Higher rank = more points (reverse index)
                                        let rank_weight = (num_options - rank) as f64 * weight
                                            / num_options as f64;
                                        for opt_result in option_results.iter_mut() {
                                            if opt_result.option_id == opt_uuid {
                                                opt_result.count += 1;
                                                opt_result.weighted_count += rank_weight;
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        total_votes += 1;
                        weighted_total += weight;
                    }
                    _ => {}
                }
            }
        }

        // Calculate percentages
        for opt_result in option_results.iter_mut() {
            if weighted_total > 0.0 {
                opt_result.percentage = (opt_result.weighted_count / weighted_total) * 100.0;
            }
        }

        // Determine winner (highest weighted count).
        // NaN-safe: a NaN `weighted_count` (e.g. from a degenerate float
        // accumulation) must never reach `partial_cmp(..).unwrap()` — that
        // would panic and take down the /votes/{id}/results handler. See
        // `select_winner` for the total-ordering used here.
        let winner = select_winner(&option_results);

        Ok(QuestionResult {
            question_id: question.id,
            question_text: question.question_text.clone(),
            question_type: question.question_type.clone(),
            total_votes,
            weighted_total,
            results: option_results,
            winner,
        })
    }

    /// Get results for a vote.
    ///
    /// **Deprecated**: Use `get_poll_results_rls` with an RLS-enabled connection instead.
    /// Note: This legacy method includes additional functionality (live result calculation)
    /// that must be handled separately when using the RLS version.
    #[deprecated(
        since = "0.2.274",
        note = "Use get_poll_results_rls with RlsConnection instead"
    )]
    #[allow(deprecated)]
    pub async fn get_results(&self, vote_id: Uuid) -> Result<Option<VoteResults>, SqlxError> {
        let vote = self.find_by_id(vote_id).await?;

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
            Some(_) => {
                // Vote not closed yet, calculate live results
                let results = self.calculate_results(vote_id).await?;
                Ok(Some(results))
            }
            None => Ok(None),
        }
    }
}

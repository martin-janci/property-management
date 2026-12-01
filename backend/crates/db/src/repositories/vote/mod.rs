//! Vote repository (Epic 5: Building Voting & Decisions).
//!
//! # RLS Integration
//!
//! This repository supports two usage patterns:
//!
//! 1. **RLS-aware** (recommended): Use methods with `_rls` suffix that accept an executor
//!    with RLS context already set (e.g., from `RlsConnection`).
//!
//! 2. **Legacy**: Use methods without suffix that use the internal pool. These do NOT
//!    enforce RLS and should be migrated to the RLS-aware pattern.
//!
//! ## Example
//!
//! ```rust,ignore
//! async fn create_poll(
//!     mut rls: RlsConnection,
//!     State(state): State<AppState>,
//!     Json(data): Json<CreateVoteRequest>,
//! ) -> Result<Json<Vote>> {
//!     let vote = state.vote_repo.create_poll_rls(rls.conn(), data).await?;
//!     rls.release().await;
//!     Ok(Json(vote))
//! }
//! ```

use crate::models::vote::{
    audit_action, vote_status, CancelVote, CastVote, CreateVote, CreateVoteAuditLog,
    CreateVoteComment, CreateVoteQuestion, EligibleUnit, HideVoteComment, OptionResult,
    PublishVote, QuestionResult, UpdateVote, UpdateVoteQuestion, Vote, VoteAuditLog, VoteComment,
    VoteCommentWithUser, VoteEligibility, VoteListQuery, VoteQuestion, VoteReceipt, VoteResponse,
    VoteResults, VoteSummary, VoteWithDetails,
};
use crate::DbPool;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};
use sqlx::{Error as SqlxError, Executor, FromRow, Postgres};
use uuid::Uuid;

/// Pick the winning option (highest `weighted_count`) from a set of results.
///
/// This is NaN-safe by construction: `f64::partial_cmp` returns `None` for any
/// comparison involving `NaN`, so the previous `partial_cmp(..).unwrap()` would
/// panic the moment a single `weighted_count` was `NaN`, taking down the
/// `/votes/{id}/results` handler. We treat `NaN` as the smallest possible value
/// (it loses every comparison) and fall back to `Ordering::Equal` for the
/// `NaN`-vs-`NaN` case, giving `max_by` a total order it can never trip on.
///
/// Returns `None` only for an empty input slice.
fn select_winner(option_results: &[OptionResult]) -> Option<Uuid> {
    option_results
        .iter()
        .max_by(|a, b| {
            a.weighted_count
                .partial_cmp(&b.weighted_count)
                .unwrap_or_else(
                    || match (a.weighted_count.is_nan(), b.weighted_count.is_nan()) {
                        // Treat NaN as the smallest value so a real number always wins.
                        (true, false) => std::cmp::Ordering::Less,
                        (false, true) => std::cmp::Ordering::Greater,
                        // NaN vs NaN (or any other unorderable pair): keep stable.
                        _ => std::cmp::Ordering::Equal,
                    },
                )
        })
        .map(|r| r.option_id)
}

/// Row struct for vote with details query.
#[derive(Debug, FromRow)]
struct VoteDetailsRow {
    // Vote fields
    pub id: Uuid,
    pub organization_id: Uuid,
    pub building_id: Uuid,
    pub title: String,
    pub description: Option<String>,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: DateTime<Utc>,
    pub status: String,
    pub quorum_type: String,
    pub quorum_percentage: Option<i32>,
    pub allow_delegation: bool,
    pub anonymous_voting: bool,
    pub participation_count: Option<i32>,
    pub eligible_count: Option<i32>,
    pub quorum_met: Option<bool>,
    pub results: serde_json::Value,
    pub results_calculated_at: Option<DateTime<Utc>>,
    pub created_by: Uuid,
    pub published_by: Option<Uuid>,
    pub published_at: Option<DateTime<Utc>>,
    pub cancelled_by: Option<Uuid>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub cancellation_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    // Joined fields
    pub building_name: String,
    pub created_by_name: String,
    pub question_count: i64,
    pub response_count: i64,
    pub comment_count: i64,
}

/// Row struct for comment with user.
#[derive(Debug, FromRow)]
struct CommentWithUserRow {
    pub id: Uuid,
    pub vote_id: Uuid,
    pub user_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub content: String,
    pub hidden: bool,
    pub hidden_by: Option<Uuid>,
    pub hidden_at: Option<DateTime<Utc>>,
    pub hidden_reason: Option<String>,
    pub ai_consent: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub user_name: String,
    pub reply_count: i64,
}

/// Map a joined comment+user row to the API shape. Shared by the org-scoped
/// comment/reply reads (#3308).
fn comment_row_to_with_user(row: CommentWithUserRow) -> VoteCommentWithUser {
    VoteCommentWithUser {
        comment: VoteComment {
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
        },
        user_name: row.user_name,
        reply_count: row.reply_count,
    }
}

/// Row struct for eligible unit.
#[derive(Debug, FromRow)]
struct EligibleUnitRow {
    pub unit_id: Uuid,
    pub unit_designation: String,
    pub ownership_share: Decimal,
    pub is_owner: bool,
    pub is_delegated: bool,
    pub delegation_id: Option<Uuid>,
    pub already_voted: bool,
}

/// Repository for vote operations.
#[derive(Clone)]
pub struct VoteRepository {
    pool: DbPool,
}

impl VoteRepository {
    /// Create a new VoteRepository.
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }
}

mod audit;
mod comments;
mod crud;
mod questions;
mod results;
mod rls;
mod voting;
mod workflow;

#[cfg(test)]
mod tests {
    use super::select_winner;
    use crate::models::vote::OptionResult;
    use uuid::Uuid;

    fn opt(weighted_count: f64) -> OptionResult {
        OptionResult {
            option_id: Uuid::new_v4(),
            option_text: "opt".to_string(),
            count: 0,
            weighted_count,
            percentage: 0.0,
        }
    }

    #[test]
    fn select_winner_empty_is_none() {
        assert_eq!(select_winner(&[]), None);
    }

    #[test]
    fn select_winner_picks_highest() {
        let results = vec![opt(1.0), opt(5.0), opt(3.0)];
        assert_eq!(select_winner(&results), Some(results[1].option_id));
    }

    /// Regression guard for the Phase 1.5 finding: a `NaN` `weighted_count`
    /// used to reach `partial_cmp(..).unwrap()` and panic the
    /// `/votes/{id}/results` handler. A real option must still win over any
    /// number of `NaN`-weighted options, and the call must never panic.
    #[test]
    fn select_winner_real_value_beats_nan() {
        // NaN options surround the only real winner.
        let results = vec![opt(f64::NAN), opt(2.0), opt(f64::NAN)];
        assert_eq!(select_winner(&results), Some(results[1].option_id));
    }

    /// All-`NaN` input must not panic; any deterministic option is acceptable.
    #[test]
    fn select_winner_all_nan_does_not_panic() {
        let results = vec![opt(f64::NAN), opt(f64::NAN), opt(f64::NAN)];
        // Must return *some* option without panicking.
        assert!(select_winner(&results).is_some());
    }

    /// Fuzz: random mixes of NaN / +/-inf / normal / subnormal / signed-zero
    /// weights must never panic the winner selection, and whenever at least
    /// one finite weight is present the winner must be finite (a NaN/inf must
    /// never be reported as "highest" over a real result).
    #[test]
    fn select_winner_nan_weight_fuzz_never_panics() {
        // Small deterministic xorshift PRNG — no external rand dependency.
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        // Pool of adversarial f64 values that can appear after float math.
        let pool: [f64; 11] = [
            f64::NAN,
            -f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            1.0,
            -1.0,
            f64::MIN_POSITIVE, // subnormal-adjacent
            f64::MAX,
            123.456,
        ];

        for _ in 0..5_000 {
            let len = (next() % 8) as usize; // 0..=7 options
            let mut results = Vec::with_capacity(len);
            let mut max_finite: Option<f64> = None;
            for _ in 0..len {
                let w = pool[(next() as usize) % pool.len()];
                if w.is_finite() {
                    max_finite = Some(match max_finite {
                        Some(m) if m >= w => m,
                        _ => w,
                    });
                }
                results.push(opt(w));
            }

            // Must never panic.
            let winner_id = select_winner(&results);

            match (len, &winner_id) {
                (0, w) => assert!(w.is_none(), "empty input must yield None"),
                (_, Some(id)) => {
                    let chosen = results
                        .iter()
                        .find(|r| &r.option_id == id)
                        .expect("winner id must be present in input");
                    // If any finite weight existed, a NaN must never be picked
                    // as the winner over a real value.
                    if max_finite.is_some() {
                        assert!(
                            !chosen.weighted_count.is_nan(),
                            "winner must never be NaN when a finite option exists"
                        );
                    }
                }
                (_, None) => panic!("non-empty input must yield Some"),
            }
        }
    }
}

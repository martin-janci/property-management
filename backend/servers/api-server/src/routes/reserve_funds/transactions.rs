//! Transaction listing/recording and inter-account transfer route surface.

use api_core::extractors::RlsConnection;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use common::errors::ErrorResponse;
use db::models::reserve_funds::{
    FundTransaction, FundTransactionType, FundTransferRequest, RecordFundTransaction,
    TransactionQuery,
};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::shared::{db_error, insert_child_error, require_manager, ApiResult};
use crate::state::AppState;

/// Transaction / transfer sub-router.
pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/{fund_id}/transactions",
            get(list_transactions).post(record_transaction),
        )
        .route("/transfers", post(transfer_funds))
}

/// Validate a transaction amount before it reaches the ledger.
///
/// The direction of a posting is carried by its type, so every type except
/// `adjustment` needs a strictly positive amount: a negative "withdrawal" used
/// to *raise* the fund balance, and a negative transfer moved money backwards.
/// An adjustment may be negative but not zero.
fn amount_error(transaction_type: FundTransactionType, amount: Decimal) -> Option<&'static str> {
    if transaction_type == FundTransactionType::Adjustment {
        amount
            .is_zero()
            .then_some("Adjustment amount must not be zero")
    } else if amount <= Decimal::ZERO {
        Some("Amount must be greater than zero")
    } else {
        None
    }
}

fn bad_request(msg: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse::bad_request(msg)),
    )
}

/// List transactions.
async fn list_transactions(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(fund_id): Path<Uuid>,
    Query(mut query): Query<TransactionQuery>,
) -> ApiResult<Json<Vec<FundTransaction>>> {
    let org_id = rls.tenant_id();
    query.fund_id = Some(fund_id);

    let out = state
        .reserve_fund_repo
        .list_transactions(&mut **rls.conn(), org_id, query)
        .await
        .map(Json)
        .map_err(|e| db_error("list transactions", e));
    rls.release().await;
    out
}

/// Record a transaction.
async fn record_transaction(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Path(fund_id): Path<Uuid>,
    Json(req): Json<RecordFundTransaction>,
) -> ApiResult<Json<FundTransaction>> {
    require_manager(&mut rls).await?;
    if let Some(msg) = amount_error(req.transaction_type, req.amount) {
        rls.release().await;
        return Err(bad_request(msg));
    }
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let out = state
        .reserve_fund_repo
        .record_transaction(rls.conn(), org_id, fund_id, req, user_id)
        .await
        .map(Json)
        .map_err(|e| insert_child_error("record transaction", "Fund not found", e));
    rls.release().await;
    out
}

/// Transfer funds between accounts.
async fn transfer_funds(
    State(state): State<AppState>,
    mut rls: RlsConnection,
    Json(req): Json<FundTransferRequest>,
) -> ApiResult<Json<(FundTransaction, FundTransaction)>> {
    require_manager(&mut rls).await?;
    let invalid = if req.from_fund_id == req.to_fund_id {
        Some("Source and destination fund must differ")
    } else {
        amount_error(FundTransactionType::Transfer, req.amount)
    };
    if let Some(msg) = invalid {
        rls.release().await;
        return Err(bad_request(msg));
    }
    let org_id = rls.tenant_id();
    let user_id = rls.user_id();
    let out = state
        .reserve_fund_repo
        .transfer_funds(rls.conn(), org_id, req, user_id)
        .await
        .map(Json)
        .map_err(|e| insert_child_error("transfer funds", "Fund not found", e));
    rls.release().await;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_positive_amounts_except_signed_adjustments() {
        let neg = Decimal::new(-100, 0);
        assert!(amount_error(FundTransactionType::Withdrawal, neg).is_some());
        assert!(amount_error(FundTransactionType::Transfer, Decimal::ZERO).is_some());
        assert!(amount_error(FundTransactionType::Contribution, Decimal::ONE).is_none());
        assert!(amount_error(FundTransactionType::Adjustment, neg).is_none());
        assert!(amount_error(FundTransactionType::Adjustment, Decimal::ZERO).is_some());
    }
}

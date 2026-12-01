//! Accounting service for bank statements and payment matching.

use chrono::{NaiveDate, Utc};
use common::errors::AppError;
use db::models::acc_config::AccBankAccount;
use db::models::accounting::{
    BankStatement, BankStatementLine, Invoice, InvoiceStatus, PaymentMatch, PaymentMatchState,
};
use db::repositories::{AccConfigRepository, AccountingRepository};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::Deserialize;
use sqlx::{Connection, PgConnection};
use std::collections::HashMap;
use std::io::Cursor;
use uuid::Uuid;

/// Payment-matching confidence weights (see [`score_invoice_match`]). Kept as
/// named `dec!` constants — parsed at compile time, in one place — so production
/// scoring and the tests that pin it can never drift apart, and a future edit to
/// a weight is a single, reviewable change. The weights sum to at most 1.0, then
/// are clamped.
///
/// Variable-symbol match — the primary "auto-match by reference" signal
/// (FR-16.8 / BR-16.8.1) and the only one strong enough on its own to clear the
/// auto-suggest threshold.
const WEIGHT_VARIABLE_SYMBOL: Decimal = dec!(0.8);
/// Amount corroboration when the line pays the invoice's remaining balance exactly.
const WEIGHT_AMOUNT_EXACT: Decimal = dec!(0.15);
/// Amount corroboration when the line is a partial payment (`0 < line ≤ remaining`).
const WEIGHT_AMOUNT_PARTIAL: Decimal = dec!(0.05);
/// Counterparty-IBAN corroboration when the line's payer account is the invoice
/// contact's IBAN.
const WEIGHT_COUNTERPARTY_IBAN: Decimal = dec!(0.05);

/// Auto-suggest threshold: a (line, invoice) pair whose confidence is at least
/// this is surfaced as a suggestion; below it the line stays unmatched for manual
/// review.
const AUTO_SUGGEST_THRESHOLD: Decimal = dec!(0.5);

/// Whether a bank statement line and an invoice are denominated in the same
/// currency. Compared case-insensitively since bank exports vary in ISO-code
/// casing (`"eur"` vs `"EUR"`). A mismatch means the amounts are not comparable
/// and a shared variable symbol must not auto-suggest a cross-currency invoice,
/// so such a pair must never match.
fn same_currency(line_currency: &str, invoice_currency: &str) -> bool {
    line_currency.eq_ignore_ascii_case(invoice_currency)
}

/// Normalise an IBAN for comparison: drop all whitespace and upper-case it, so
/// `"sk11 1000"` and `"SK111000"` compare equal. Bank exports vary in casing
/// and grouping; the counterparty IBAN on a statement line and the IBAN stored
/// on a contact must be compared on their canonical form, not byte-for-byte.
fn normalize_iban(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

/// Keep only the candidates whose due date is nearest (in absolute days) to
/// `booking_date`. Ties are all retained; an empty input stays empty.
fn closest_due_date<T>(
    booking_date: NaiveDate,
    candidates: Vec<T>,
    due_date: impl Fn(&T) -> NaiveDate,
) -> Vec<T> {
    let distance = |c: &T| (booking_date - due_date(c)).num_days().abs();
    let Some(min) = candidates.iter().map(&distance).min() else {
        return candidates;
    };
    candidates
        .into_iter()
        .filter(|c| distance(c) == min)
        .collect()
}

/// Confidence that bank statement `line` pays `invoice`, as a `0.0..=1.0` score.
///
/// Signals (the weights sum to at most 1.0, then are clamped):
/// 1. Variable-symbol match — 0.8, the primary "auto-match by reference" signal
///    (FR-16.8 / BR-16.8.1) and the only one strong enough on its own to clear
///    the auto-suggest threshold.
/// 2. Amount corroboration — 0.15 when the line pays the invoice's remaining
///    balance exactly, 0.05 when it is a partial payment (`0 < line ≤ remaining`).
/// 3. Counterparty-IBAN corroboration — 0.05 when the line's payer account is the
///    invoice contact's IBAN.
///
/// `line_iban` is the line's counterparty IBAN already in canonical form (see
/// [`normalize_iban`]); `contact_iban` maps each contact id to its canonical IBAN.
fn score_invoice_match(
    line: &BankStatementLine,
    invoice: &Invoice,
    line_iban: Option<&str>,
    contact_iban: &HashMap<Uuid, String>,
) -> Decimal {
    // A bank line and an invoice in different currencies are never a match:
    // amounts across currencies are not comparable, and a shared variable symbol
    // must not auto-suggest a cross-currency invoice. Mismatched currency scores
    // zero — below any threshold — so the line stays unmatched for manual review.
    if !same_currency(&line.currency, &invoice.currency) {
        return Decimal::ZERO;
    }

    let mut confidence = Decimal::ZERO;

    // 1. Variable Symbol match (highest weight).
    if let (Some(l_vs), Some(i_vs)) = (&line.variable_symbol, &invoice.variable_symbol) {
        if l_vs == i_vs && !l_vs.is_empty() {
            confidence += WEIGHT_VARIABLE_SYMBOL;
        }
    }

    // 2. Amount match (corroboration / tie-breaker).
    let remaining_amount = invoice.total_amount - invoice.paid_amount;
    if line.amount == remaining_amount {
        confidence += WEIGHT_AMOUNT_EXACT;
    } else if line.amount > Decimal::ZERO && line.amount <= remaining_amount {
        confidence += WEIGHT_AMOUNT_PARTIAL;
    }

    // 3. Counterparty IBAN match (corroboration / tie-breaker). When several
    //    invoices share a variable symbol (e.g. a tenant's recurring monthly
    //    invoices), a matching payer account promotes the invoice whose contact
    //    actually owns the originating IBAN above its VS-only peers.
    if let Some(l_iban) = line_iban {
        if contact_iban.get(&invoice.contact_id).map(String::as_str) == Some(l_iban) {
            confidence += WEIGHT_COUNTERPARTY_IBAN;
        }
    }

    // Confidence is a 0..1 score; the weights above sum to at most 1.0, but
    // clamp defensively so future signals can't overflow the documented range.
    confidence.min(Decimal::ONE)
}

#[derive(Debug, Deserialize)]
struct CsvLine {
    date: String,
    amount: Decimal,
    currency: String,
    counterparty_iban: Option<String>,
    variable_symbol: Option<String>,
    reference: Option<String>,
}

#[derive(Clone)]
pub struct AccountingService {
    repo: AccountingRepository,
    config_repo: AccConfigRepository,
}

impl AccountingService {
    pub fn new(repo: AccountingRepository, config_repo: AccConfigRepository) -> Self {
        Self { repo, config_repo }
    }

    /// The IBAN to record as the statement's own account.
    ///
    /// Bank-statement CSV exports carry only counterparty IBANs, never the
    /// account the statement belongs to, so it is sourced from the company's
    /// configured bank account (UC-ACC-02.10). Falls back to an empty string
    /// when no bank account is configured yet, instead of a hardcoded
    /// placeholder.
    fn statement_account_iban(account: Option<&AccBankAccount>) -> String {
        account.map(|a| a.iban.clone()).unwrap_or_default()
    }

    /// Process a bank statement upload.
    pub async fn process_statement_upload(
        &self,
        executor: &mut PgConnection,
        tenant_id: Uuid,
        filename: String,
        content: &[u8],
    ) -> Result<BankStatement, AppError> {
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_reader(Cursor::new(content));

        // Source the statement's own account IBAN from the company's configured
        // bank account (UC-ACC-02.10) rather than a hardcoded placeholder. The
        // company base currency drives currency-matched default selection,
        // mirroring how invoices/documents resolve the paying account. These are
        // read-only lookups and run before the write transaction opens.
        let base_currency = self
            .config_repo
            .get_company_settings_rls(&mut *executor)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .map(|s| s.base_currency)
            .unwrap_or_default();
        let account = self
            .config_repo
            .resolve_bank_account_for_currency_rls(&mut *executor, &base_currency)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let account_iban = Self::statement_account_iban(account.as_ref());

        // Atomicity: every DB write for one upload — the `bank_statement` row,
        // each parsed `bank_statement_line`, and the payment-matcher side
        // effects — must land together or not at all. Previously each write ran
        // in the connection's autocommit mode with no enclosing transaction, so
        // a mid-file failure (an unparseable row, an invalid date on line N, a
        // DB error) returned an error to the caller while the already-inserted
        // statement header and its first N-1 lines stayed committed — orphaned,
        // partial state that a retry then duplicated. Wrap the whole operation
        // in a single transaction so any `?` below rolls everything back
        // cleanly. The RLS GUCs are session-scoped (`set_config(..., is_local
        // => false)` in migration 00006), so they remain in force inside this
        // transaction on the same connection.
        let mut tx = executor
            .begin()
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // Create statement
        let statement = self
            .repo
            .create_bank_statement_rls(&mut *tx, tenant_id, filename, None, account_iban)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        for result in rdr.deserialize() {
            let record: CsvLine =
                result.map_err(|e| AppError::BadRequest(format!("CSV parse error: {}", e)))?;

            let booking_date = NaiveDate::parse_from_str(&record.date, "%Y-%m-%d")
                .or_else(|_| NaiveDate::parse_from_str(&record.date, "%d.%m.%Y")) // Support common CZ format
                .map_err(|e| {
                    AppError::BadRequest(format!("Invalid date format {}: {}", record.date, e))
                })?;

            let line = BankStatementLine {
                id: Uuid::new_v4(),
                statement_id: statement.id,
                tenant_id,
                booking_date,
                amount: record.amount,
                currency: record.currency,
                counterparty_iban: record.counterparty_iban,
                variable_symbol: record.variable_symbol,
                raw_ref: record.reference,
                match_state: "unmatched".to_string(),
            };

            self.repo
                .create_bank_statement_line_rls(&mut *tx, line)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        // Trigger matcher on the SAME transaction: `Transaction` derefs to the
        // underlying `PgConnection`, so `&mut *tx` enlists the matcher's writes
        // in this transaction too.
        self.run_payment_matcher(&mut tx, tenant_id, statement.id)
            .await?;

        // Commit only once every write succeeded. On any earlier error `tx` is
        // dropped unwound, rolling back the statement, its lines, and any
        // matcher rows.
        tx.commit()
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(statement)
    }

    /// Run the payment matching engine for a statement.
    pub async fn run_payment_matcher(
        &self,
        executor: &mut PgConnection,
        tenant_id: Uuid,
        statement_id: Uuid,
    ) -> Result<(), AppError> {
        let lines = self
            .repo
            .list_bank_statement_lines_for_tenant(&mut *executor, tenant_id, statement_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        let open_invoices = self
            .repo
            .list_invoices_for_tenant(&mut *executor, tenant_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // Filter for open invoices (Issued, PartiallyPaid)
        let open_invoices: Vec<Invoice> = open_invoices
            .into_iter()
            .filter(|inv| {
                inv.status == InvoiceStatus::Issued || inv.status == InvoiceStatus::PartiallyPaid
            })
            .collect();

        // Contact IBANs, keyed by contact id, for the counterparty-IBAN
        // corroboration below. An invoice carries no IBAN of its own — the
        // payer's account lives on its `Contact` — so we resolve it once here
        // instead of per (line, invoice) pair. Only non-empty IBANs are kept,
        // in canonical form.
        let contact_iban: HashMap<Uuid, String> = self
            .repo
            .list_contacts_for_tenant(&mut *executor, tenant_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .into_iter()
            .filter_map(|c| {
                c.iban
                    .map(|i| normalize_iban(&i))
                    .filter(|i| !i.is_empty())
                    .map(|i| (c.id, i))
            })
            .collect();

        let threshold = AUTO_SUGGEST_THRESHOLD;

        for line in lines {
            if line.match_state != "unmatched" && line.match_state != "suggested" {
                continue;
            }

            // Score every open invoice for this line, then surface only the
            // best-scoring tier. Previously EVERY invoice that cleared the
            // auto-suggest threshold was upserted as a suggestion with no
            // `break`, so a line sharing a variable symbol with N open invoices
            // was auto-suggested against all N — burying the genuinely-best
            // candidate under strictly-worse ones and over-generating
            // PaymentMatch rows a human then has to reject. We now keep the
            // maximum-confidence candidates only, with ties retained so
            // genuinely equally-good invoices are all surfaced for manual
            // disambiguation.
            let mut scored: Vec<(&Invoice, Decimal)> = Vec::new();

            // The line's counterparty IBAN in canonical form, resolved once per
            // line for the IBAN corroboration below.
            let line_iban = line
                .counterparty_iban
                .as_deref()
                .map(normalize_iban)
                .filter(|i| !i.is_empty());

            for invoice in &open_invoices {
                // Per-(line, invoice) confidence. Date proximity is deliberately
                // NOT part of the score: it only breaks ties between equal-
                // confidence candidates below (see `closest_due_date`), so it can
                // never lift a line over the auto-suggest threshold on its own.
                let confidence =
                    score_invoice_match(&line, invoice, line_iban.as_deref(), &contact_iban);

                if confidence >= threshold {
                    scored.push((invoice, confidence));
                }
            }

            // Retain only the candidates at the highest confidence (ties kept).
            let Some(best_confidence) = scored.iter().map(|(_, c)| *c).max() else {
                continue;
            };

            // Among equal-confidence candidates (typically recurring invoices
            // sharing VS, amount and payer IBAN), keep the one(s) whose due
            // date is closest to the booking date; genuine ties stay.
            let best: Vec<(&Invoice, Decimal)> = scored
                .iter()
                .filter(|(_, c)| *c == best_confidence)
                .copied()
                .collect();
            let best = closest_due_date(line.booking_date, best, |(inv, _)| inv.due_date);

            let mut suggested_any = false;
            for (invoice, confidence) in best.iter() {
                let p_match = PaymentMatch {
                    id: Uuid::new_v4(),
                    tenant_id,
                    statement_line_id: line.id,
                    invoice_id: invoice.id,
                    confidence: *confidence,
                    decided_by: None,
                    decided_at: None,
                    state: PaymentMatchState::Suggested,
                };
                self.repo
                    .upsert_payment_match_rls(&mut *executor, p_match)
                    .await
                    .map_err(|e| AppError::Database(e.to_string()))?;
                suggested_any = true;
            }

            if suggested_any {
                self.repo
                    .update_bank_statement_line_match_state_rls(
                        &mut *executor,
                        line.id,
                        "suggested".to_string(),
                    )
                    .await
                    .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }

        Ok(())
    }

    /// Lock a payment match of `tenant_id` (`SELECT ... FOR UPDATE`) so that
    /// concurrent confirm/reject calls on the same match serialize and the
    /// state check below cannot be raced.
    async fn lock_payment_match(
        conn: &mut PgConnection,
        tenant_id: Uuid,
        match_id: Uuid,
    ) -> Result<PaymentMatch, AppError> {
        sqlx::query_as::<_, PaymentMatch>(
            "SELECT * FROM payment_match WHERE id = $1 AND tenant_id = $2 FOR UPDATE",
        )
        .bind(match_id)
        .bind(tenant_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| AppError::NotFound(format!("Match {} not found", match_id)))
    }

    /// Lock a bank statement line of `tenant_id` (`SELECT ... FOR UPDATE`).
    /// Confirming any match on a line takes this lock, so confirms of sibling
    /// matches (ties kept by the matcher) on the same line serialize.
    async fn lock_statement_line(
        conn: &mut PgConnection,
        tenant_id: Uuid,
        line_id: Uuid,
    ) -> Result<BankStatementLine, AppError> {
        sqlx::query_as::<_, BankStatementLine>(
            "SELECT * FROM bank_statement_line WHERE id = $1 AND tenant_id = $2 FOR UPDATE",
        )
        .bind(line_id)
        .bind(tenant_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?
        .ok_or_else(|| {
            // 404, not 500 (#1827): a missing/RLS-excluded statement line is a
            // stale/cross-tenant id on the match — a client error.
            AppError::NotFound(format!("Statement line {} not found", line_id))
        })
    }

    /// Confirm a suggested payment match.
    ///
    /// Runs in one transaction with the match and its statement line locked:
    /// either every write (match state, sibling rejection, line state, invoice
    /// `paid_amount`) lands, or none does. A statement line's money is applied
    /// to at most one invoice — confirming a match rejects its still-suggested
    /// siblings, and confirming when another match on the line is already
    /// confirmed is a `Conflict`.
    pub async fn confirm_match(
        &self,
        executor: &mut PgConnection,
        tenant_id: Uuid,
        match_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        let mut tx = executor
            .begin()
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // Explicit tenant predicate: a foreign match id is NotFound (404).
        let p_match = Self::lock_payment_match(&mut tx, tenant_id, match_id).await?;

        // PAP-325: enforce legal transitions. Only a `Suggested` match may be
        // confirmed. Re-confirming an already-`Confirmed` match is an idempotent
        // no-op (do NOT re-apply `paid_amount`). A `Rejected` match is terminal —
        // confirming it would re-apply `paid_amount` and inflate the invoice.
        match p_match.state {
            PaymentMatchState::Confirmed => return Ok(()),
            PaymentMatchState::Rejected => {
                return Err(AppError::Conflict(format!(
                    "Match {match_id} is rejected and cannot be confirmed"
                )));
            }
            PaymentMatchState::Suggested => {}
        }

        let line = Self::lock_statement_line(&mut tx, tenant_id, p_match.statement_line_id).await?;

        // One bank line pays at most one invoice: refuse if the line is already
        // matched or any sibling match on it is already confirmed. Without this,
        // tied suggestions for one line could each be confirmed and the same
        // cash would be added to several invoices' `paid_amount`.
        let siblings = self
            .repo
            .list_payment_matches_by_line_rls(&mut *tx, p_match.statement_line_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let sibling_confirmed = siblings
            .iter()
            .any(|m| m.id != p_match.id && m.state == PaymentMatchState::Confirmed);
        if line.match_state == "matched" || sibling_confirmed {
            return Err(AppError::Conflict(format!(
                "Statement line {} is already matched to another invoice",
                line.id
            )));
        }

        // Currency guard (cross-currency blind-match defense). A statement line
        // and the invoice it is matched against must share a currency before we
        // apply `line.amount` to the invoice's `paid_amount`. Without this, a
        // confirm would add e.g. a EUR line amount straight onto a CZK invoice's
        // paid total — amounts in different currencies are not comparable and
        // must never be summed. The suggest-scorer already refuses to *propose*
        // a cross-currency match (see `same_currency` in `score_invoice_match`),
        // but `confirm_match` operates on a match id directly (a mismatched match
        // can predate the scorer guard or arrive via another path), so the
        // invariant has to be re-asserted here, before any financial mutation.
        let invoice = self
            .repo
            .find_invoice_for_tenant(&mut *tx, tenant_id, p_match.invoice_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| {
                AppError::NotFound(format!("Invoice {} not found", p_match.invoice_id))
            })?;
        if !same_currency(&line.currency, &invoice.currency) {
            return Err(AppError::Conflict(format!(
                "Match {match_id} links a {} statement line to a {} invoice; \
                 cross-currency matches cannot be confirmed",
                line.currency, invoice.currency
            )));
        }
        // A cancelled invoice cannot take a payment (the paid-amount update
        // below would refuse it); reject before any write.
        if invoice.status == InvoiceStatus::Cancelled {
            return Err(AppError::Conflict(format!(
                "Invoice {} is cancelled; match {match_id} cannot be confirmed",
                invoice.id
            )));
        }

        let decided_at = Utc::now();

        // 1. Update match state
        let mut updated_match = p_match.clone();
        updated_match.state = PaymentMatchState::Confirmed;
        updated_match.decided_by = Some(user_id);
        updated_match.decided_at = Some(decided_at);
        self.repo
            .upsert_payment_match_rls(&mut *tx, updated_match)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // 1b. Reject the line's other still-suggested matches: the line's money
        //     now belongs to this invoice, so the siblings can never be applied.
        sqlx::query(
            r#"
            UPDATE payment_match
            SET state = 'rejected', decided_by = $3, decided_at = $4
            WHERE statement_line_id = $1 AND id <> $2 AND state = 'suggested'
            "#,
        )
        .bind(p_match.statement_line_id)
        .bind(p_match.id)
        .bind(user_id)
        .bind(decided_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;

        // 2. Update statement line state
        self.repo
            .update_bank_statement_line_match_state_rls(
                &mut *tx,
                p_match.statement_line_id,
                "matched".to_string(),
            )
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // 3. Update invoice paid_amount and status
        self.repo
            .update_invoice_payment_status_rls(&mut *tx, p_match.invoice_id, line.amount)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?
            .ok_or_else(|| {
                AppError::NotFound(format!("Invoice {} not found", p_match.invoice_id))
            })?;

        // Commit only once every write succeeded; any `?` above drops `tx` and
        // rolls back.
        tx.commit()
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }

    /// Reject a suggested payment match.
    ///
    /// Runs in one transaction with the match and its statement line locked,
    /// so a failure part-way (e.g. the invoice was cancelled) leaves nothing
    /// half-applied.
    pub async fn reject_match(
        &self,
        executor: &mut PgConnection,
        tenant_id: Uuid,
        match_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        let mut tx = executor
            .begin()
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // Explicit tenant predicate: a foreign match id is NotFound (404).
        let p_match = Self::lock_payment_match(&mut tx, tenant_id, match_id).await?;

        // PAP-325: enforce legal transitions. Rejecting an already-`Rejected`
        // match is an idempotent no-op. Rejecting a `Confirmed` match is an
        // explicit "unapply" — we must subtract the previously-applied
        // `paid_amount` so AR/paid totals stay consistent.
        let was_confirmed = match p_match.state {
            PaymentMatchState::Rejected => return Ok(()),
            PaymentMatchState::Confirmed => true,
            PaymentMatchState::Suggested => false,
        };

        // Lock the line in the same order as `confirm_match` (match, then line).
        let line = Self::lock_statement_line(&mut tx, tenant_id, p_match.statement_line_id).await?;

        // 1. Update match state
        let mut updated_match = p_match.clone();
        updated_match.state = PaymentMatchState::Rejected;
        updated_match.decided_by = Some(user_id);
        updated_match.decided_at = Some(Utc::now());
        self.repo
            .upsert_payment_match_rls(&mut *tx, updated_match)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        // 2. Unapply a previously-confirmed payment: subtract the line amount
        //    delta and recompute invoice status so paid totals revert.
        if was_confirmed {
            self.repo
                .update_invoice_payment_status_rls(&mut *tx, p_match.invoice_id, -line.amount)
                .await
                .map_err(|e| AppError::Database(e.to_string()))?
                .ok_or_else(|| {
                    AppError::Conflict(format!(
                        "Invoice {} not found or cancelled; match {match_id} cannot be unapplied",
                        p_match.invoice_id
                    ))
                })?;
        }

        // 3. Recompute the statement line state from the remaining matches:
        //    still `matched` if another match is confirmed, `suggested` if any
        //    suggestion remains, otherwise `unmatched`.
        let other_matches = self
            .repo
            .list_payment_matches_by_line_rls(&mut *tx, p_match.statement_line_id)
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;
        let others = other_matches.iter().filter(|m| m.id != p_match.id);
        let new_state = if others
            .clone()
            .any(|m| m.state == PaymentMatchState::Confirmed)
        {
            "matched"
        } else if others
            .clone()
            .any(|m| m.state == PaymentMatchState::Suggested)
        {
            "suggested"
        } else {
            "unmatched"
        };
        if line.match_state != new_state {
            self.repo
                .update_bank_statement_line_match_state_rls(
                    &mut *tx,
                    p_match.statement_line_id,
                    new_state.to_string(),
                )
                .await
                .map_err(|e| AppError::Database(e.to_string()))?;
        }

        tx.commit()
            .await
            .map_err(|e| AppError::Database(e.to_string()))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank_account(iban: &str) -> AccBankAccount {
        let now = Utc::now();
        AccBankAccount {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            label: "main".to_string(),
            iban: iban.to_string(),
            swift: None,
            bank_name: None,
            currency: "EUR".to_string(),
            is_default: true,
            is_active: true,
            created_at: now,
            updated_at: now,
        }
    }

    // Regression: the statement's own-account IBAN must come from the company's
    // configured bank account, never a hardcoded placeholder (the old code used
    // "CZ0000000000000000000000").
    #[test]
    fn statement_account_iban_uses_configured_account() {
        let account = bank_account("SK9611000000002918599669");
        assert_eq!(
            AccountingService::statement_account_iban(Some(&account)),
            "SK9611000000002918599669",
        );
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    // Recurring monthly invoices share VS, amount and payer IBAN, so they all
    // tie on confidence; the payment booked on 2026-03-14 belongs to the
    // invoice due 2026-03-15, not to January's or February's.
    #[test]
    fn closest_due_date_picks_nearest_recurring_invoice() {
        let due = vec![
            ("jan", d(2026, 1, 15)),
            ("feb", d(2026, 2, 15)),
            ("mar", d(2026, 3, 15)),
        ];
        let picked = closest_due_date(d(2026, 3, 14), due, |(_, dd)| *dd);
        assert_eq!(picked, vec![("mar", d(2026, 3, 15))]);
    }

    #[test]
    fn closest_due_date_keeps_genuine_ties() {
        let due = vec![
            ("a", d(2026, 3, 10)),
            ("b", d(2026, 3, 20)),
            ("c", d(2026, 1, 1)),
        ];
        let picked = closest_due_date(d(2026, 3, 15), due, |(_, dd)| *dd);
        assert_eq!(
            picked.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            vec!["a", "b"]
        );
    }

    #[test]
    fn closest_due_date_empty_input() {
        let picked: Vec<NaiveDate> = closest_due_date(d(2026, 3, 15), vec![], |x| *x);
        assert!(picked.is_empty());
    }

    #[test]
    fn statement_account_iban_falls_back_to_empty_when_unconfigured() {
        assert_eq!(AccountingService::statement_account_iban(None), "");
    }

    // The payment-matching confidence weights and the auto-suggest threshold are
    // named `dec!` constants (parsed at compile time, in one place). This test
    // references those same constants — not re-declared local copies — so it
    // genuinely pins production scoring: a future edit to a weight that broke an
    // invariant would fail here rather than passing against a stale literal. It
    // asserts the documented 0..1 scoring invariants (FR-16.8):
    //   - a Variable-Symbol match alone (0.8) must clear the auto-suggest threshold
    //     (0.5), since VS is the only signal strong enough on its own;
    //   - amount/IBAN corroboration alone must NOT clear it;
    //   - the full weight set must sum to exactly 1.0 (the clamped maximum).
    #[test]
    fn confidence_weights_match_documented_scoring_invariants() {
        // VS match alone clears the auto-suggest threshold.
        assert!(
            WEIGHT_VARIABLE_SYMBOL >= AUTO_SUGGEST_THRESHOLD,
            "VS match must auto-suggest on its own"
        );
        // Corroboration signals alone must never clear the threshold.
        assert!(WEIGHT_AMOUNT_EXACT < AUTO_SUGGEST_THRESHOLD);
        assert!(WEIGHT_AMOUNT_PARTIAL < AUTO_SUGGEST_THRESHOLD);
        assert!(WEIGHT_COUNTERPARTY_IBAN < AUTO_SUGGEST_THRESHOLD);
        // Exact-amount corroboration outweighs partial-amount corroboration.
        assert!(WEIGHT_AMOUNT_EXACT > WEIGHT_AMOUNT_PARTIAL);
        // The strongest combination (VS + exact amount + IBAN) sums to the
        // documented maximum of 1.0, so the `.min(Decimal::ONE)` clamp is exact,
        // never lossy.
        assert_eq!(
            WEIGHT_VARIABLE_SYMBOL + WEIGHT_AMOUNT_EXACT + WEIGHT_COUNTERPARTY_IBAN,
            Decimal::ONE
        );
    }

    // The exact weight values are a contract (they appear in docs and drive the
    // scored output asserted elsewhere), so pin them literally too: the invariants
    // above would still hold under a proportional rescale of every weight, which
    // would nonetheless change the numeric confidence surfaced to users.
    #[test]
    fn confidence_weights_have_expected_values() {
        assert_eq!(WEIGHT_VARIABLE_SYMBOL, dec!(0.8));
        assert_eq!(WEIGHT_AMOUNT_EXACT, dec!(0.15));
        assert_eq!(WEIGHT_AMOUNT_PARTIAL, dec!(0.05));
        assert_eq!(WEIGHT_COUNTERPARTY_IBAN, dec!(0.05));
        assert_eq!(AUTO_SUGGEST_THRESHOLD, dec!(0.5));
    }

    // The currency guard is case-insensitive and rejects differing currencies.
    // Pinned directly on the helper so the cross-currency invariant is anchored
    // independently of the full scoring path.
    #[test]
    fn same_currency_is_case_insensitive_and_rejects_mismatches() {
        assert!(same_currency("EUR", "EUR"));
        assert!(same_currency("eur", "EUR"));
        assert!(same_currency("Eur", "eUR"));
        assert!(!same_currency("EUR", "CZK"));
        assert!(!same_currency("CZK", "EUR"));
    }

    fn ts_line(amount: Decimal, currency: &str, vs: Option<&str>) -> BankStatementLine {
        BankStatementLine {
            id: Uuid::new_v4(),
            statement_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            booking_date: d(2026, 3, 14),
            amount,
            currency: currency.to_string(),
            counterparty_iban: None,
            variable_symbol: vs.map(|s| s.to_string()),
            raw_ref: None,
            match_state: "unmatched".to_string(),
        }
    }

    fn inv(total: Decimal, paid: Decimal, currency: &str, vs: Option<&str>) -> Invoice {
        let now = Utc::now();
        Invoice {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            contact_id: Uuid::new_v4(),
            number: "2026-001".to_string(),
            issue_date: d(2026, 3, 1),
            due_date: d(2026, 3, 15),
            taxable_supply_date: None,
            currency: currency.to_string(),
            total_amount: total,
            base_amount: total,
            vat_amount: Decimal::ZERO,
            variable_symbol: vs.map(|s| s.to_string()),
            status: InvoiceStatus::Issued,
            paid_amount: paid,
            created_at: now,
            updated_at: now,
        }
    }

    // Regression (code-review: matcher ignored currency): a bank statement line
    // must never be matched to an invoice denominated in a DIFFERENT currency.
    // Amounts across currencies are not comparable, and a shared variable symbol
    // must not auto-suggest a cross-currency invoice. Here a 100 EUR line shares
    // VS "1234" and an equal nominal amount with a 100 CZK invoice — before the
    // fix this scored 0.8 (VS) + 0.15 (exact amount) = 0.95 and was auto-suggested;
    // it must now score exactly zero, below any threshold.
    #[test]
    fn cross_currency_line_and_invoice_never_match() {
        let empty: HashMap<Uuid, String> = HashMap::new();
        let line = ts_line(dec!(100), "EUR", Some("1234"));
        let invoice = inv(dec!(100), Decimal::ZERO, "CZK", Some("1234"));
        let score = score_invoice_match(&line, &invoice, None, &empty);
        assert_eq!(
            score,
            Decimal::ZERO,
            "a EUR line must not match a CZK invoice even on a shared VS and equal nominal amount",
        );
    }

    // The currency guard must not suppress a legitimate same-currency match: the
    // VS match (0.8) plus exact-amount corroboration (0.15) clears the threshold.
    #[test]
    fn same_currency_matches_on_variable_symbol_and_amount() {
        let empty: HashMap<Uuid, String> = HashMap::new();
        let line = ts_line(dec!(100), "EUR", Some("1234"));
        let invoice = inv(dec!(100), Decimal::ZERO, "EUR", Some("1234"));
        let score = score_invoice_match(&line, &invoice, None, &empty);
        assert_eq!(score, dec!(0.95));
    }

    // Currency comparison is case-insensitive: "eur" and "EUR" are one currency,
    // so a case-only difference must still match (bank exports vary in casing).
    #[test]
    fn currency_match_is_case_insensitive() {
        let empty: HashMap<Uuid, String> = HashMap::new();
        let line = ts_line(dec!(100), "eur", Some("1234"));
        let invoice = inv(dec!(100), Decimal::ZERO, "EUR", Some("1234"));
        let score = score_invoice_match(&line, &invoice, None, &empty);
        assert!(
            score >= dec!(0.5),
            "a case-only currency difference must still clear the auto-suggest threshold",
        );
    }
}

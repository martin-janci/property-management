//! Financial repository (Epic 11).
//!
//! Provides database operations for financial accounts, transactions,
//! invoices, payments, and related financial management.

use crate::models::financial::{
    ARReportEntry, ARReportTotals, AccountTransaction, AccountsReceivableReport, CreateFeeSchedule,
    CreateFinancialAccount, CreateInvoice, CreateInvoiceItem, CreateTransaction, FeeSchedule,
    FinancialAccount, FinancialAccountResponse, Invoice, InvoiceItem, InvoiceResponse,
    InvoiceStatus, LateFeeConfig, ListInvoicesResponse, NewPaymentWebhookDeadLetter,
    OnlinePaymentSession, Payment, PaymentAllocation, PaymentResponse, PaymentWebhookDeadLetter,
    RecordPayment, ReminderSchedule, TransactionType, UnitCreditBalance, UnitFee,
};
use crate::DbPool;
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::Error as SqlxError;
use sqlx::PgConnection;
use uuid::Uuid;

/// Optional filters for the org-wide payments list (`GET /payments`).
#[derive(Debug, Clone, Default)]
pub struct PaymentListFilter {
    /// Payment status (`pending|completed|failed|refunded|cancelled`).
    pub status: Option<String>,
    /// Only payments of units in this building.
    pub building_id: Option<Uuid>,
    /// Only payments made on or after this date.
    pub from_date: Option<NaiveDate>,
    /// Only payments made on or before this date.
    pub to_date: Option<NaiveDate>,
}

/// Per-line and document totals of a new invoice, computed with checked
/// `Decimal` arithmetic.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceAmounts {
    /// `(amount, tax_amount)` per request line, in request order.
    pub lines: Vec<(Decimal, Option<Decimal>)>,
    pub subtotal: Decimal,
    pub tax_amount: Decimal,
    pub total: Decimal,
}

/// Round a monetary amount to cents, half away from zero (the rounding
/// Postgres applies when storing into a `DECIMAL(15,2)` column).
fn round_money(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
}

/// Compute invoice line and document totals from request items. Returns `None`
/// when any multiplication/addition overflows the `Decimal` range (request
/// supplied `quantity * unit_price` must never panic the server).
pub fn compute_invoice_amounts(items: &[CreateInvoiceItem]) -> Option<InvoiceAmounts> {
    let hundred = Decimal::from(100);
    let mut lines = Vec::with_capacity(items.len());
    let mut subtotal = Decimal::ZERO;
    let mut tax_amount = Decimal::ZERO;
    for item in items {
        // Round every line to cents *before* summing. The columns are
        // DECIMAL(15,2), so Postgres rounds each stored line anyway; summing
        // the unrounded values made the stored subtotal/tax/total drift from
        // the sum of the stored lines by a cent or more.
        let amount = round_money(item.quantity.checked_mul(item.unit_price)?);
        let tax = match item.tax_rate {
            Some(rate) => Some(round_money(amount.checked_mul(rate)?.checked_div(hundred)?)),
            None => None,
        };
        subtotal = subtotal.checked_add(amount)?;
        if let Some(t) = tax {
            tax_amount = tax_amount.checked_add(t)?;
        }
        lines.push((amount, tax));
    }
    let total = subtotal.checked_add(tax_amount)?;
    Some(InvoiceAmounts {
        lines,
        subtotal,
        tax_amount,
        total,
    })
}

/// Repository for financial operations.
#[derive(Clone)]
pub struct FinancialRepository {
    pool: DbPool,
}

impl FinancialRepository {
    /// Create a new FinancialRepository.
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    // ========================================================================
    // FINANCIAL ACCOUNTS (Story 11.1)
    // ========================================================================

    /// Create a financial account.
    pub async fn create_account(
        &self,
        org_id: Uuid,
        data: CreateFinancialAccount,
    ) -> Result<FinancialAccount, SqlxError> {
        let account = sqlx::query_as::<_, FinancialAccount>(
            r#"
            INSERT INTO financial_accounts (
                organization_id, building_id, unit_id, name, account_type,
                description, currency, balance, opening_balance, is_active
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, true)
            RETURNING *
            "#,
        )
        .bind(org_id)
        .bind(data.building_id)
        .bind(data.unit_id)
        .bind(&data.name)
        .bind(data.account_type)
        .bind(&data.description)
        .bind(&data.currency)
        .bind(data.opening_balance)
        .fetch_one(&self.pool)
        .await?;

        Ok(account)
    }

    // ========================================================================
    // ORG-SCOPE OWNERSHIP CHECKS
    //
    // Handlers resolve the caller's organization and must confirm that every
    // nested id taken from a path or body belongs to it before using it. Each
    // helper answers "does this id belong to `org_id`?" so a foreign id can
    // be rejected (404) instead of being written across tenants.
    // ========================================================================

    /// Organization that owns `unit_id` (unit -> building -> organization).
    pub async fn get_unit_organization(&self, unit_id: Uuid) -> Result<Option<Uuid>, SqlxError> {
        sqlx::query_scalar::<_, Uuid>(
            r#"
            SELECT b.organization_id FROM units u
            JOIN buildings b ON b.id = u.building_id
            WHERE u.id = $1
            "#,
        )
        .bind(unit_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Whether `unit_id` belongs to a building of `org_id`.
    pub async fn unit_in_org(&self, unit_id: Uuid, org_id: Uuid) -> Result<bool, SqlxError> {
        Ok(self.get_unit_organization(unit_id).await? == Some(org_id))
    }

    /// Whether `building_id` belongs to `org_id`.
    pub async fn building_in_org(
        &self,
        building_id: Uuid,
        org_id: Uuid,
    ) -> Result<bool, SqlxError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM buildings WHERE id = $1 AND organization_id = $2)",
        )
        .bind(building_id)
        .bind(org_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Whether every id in `ids` is a financial account of `org_id`.
    pub async fn accounts_in_org(&self, ids: &[Uuid], org_id: Uuid) -> Result<bool, SqlxError> {
        self.all_in_org(
            "SELECT COUNT(DISTINCT id) FROM financial_accounts WHERE id = ANY($1) AND organization_id = $2",
            ids,
            org_id,
        )
        .await
    }

    /// Whether every id in `ids` is an invoice of `org_id`.
    pub async fn invoices_in_org(&self, ids: &[Uuid], org_id: Uuid) -> Result<bool, SqlxError> {
        self.all_in_org(
            "SELECT COUNT(DISTINCT id) FROM invoices WHERE id = ANY($1) AND organization_id = $2",
            ids,
            org_id,
        )
        .await
    }

    /// Whether every id in `ids` is a payment of `org_id`.
    pub async fn payments_in_org(&self, ids: &[Uuid], org_id: Uuid) -> Result<bool, SqlxError> {
        self.all_in_org(
            "SELECT COUNT(DISTINCT id) FROM payments WHERE id = ANY($1) AND organization_id = $2",
            ids,
            org_id,
        )
        .await
    }

    /// Whether every id in `ids` is a fee schedule of `org_id`.
    pub async fn fee_schedules_in_org(
        &self,
        ids: &[Uuid],
        org_id: Uuid,
    ) -> Result<bool, SqlxError> {
        self.all_in_org(
            "SELECT COUNT(DISTINCT id) FROM fee_schedules WHERE id = ANY($1) AND organization_id = $2",
            ids,
            org_id,
        )
        .await
    }

    /// Whether every id in `ids` is a meter reading of a meter owned by `org_id`.
    pub async fn meter_readings_in_org(
        &self,
        ids: &[Uuid],
        org_id: Uuid,
    ) -> Result<bool, SqlxError> {
        self.all_in_org(
            r#"
            SELECT COUNT(DISTINCT mr.id) FROM meter_readings mr
            JOIN meters m ON m.id = mr.meter_id
            WHERE mr.id = ANY($1) AND m.organization_id = $2
            "#,
            ids,
            org_id,
        )
        .await
    }

    /// Shared body for the `*_in_org` checks: `sql` must count the distinct
    /// ids from `$1` that belong to `$2`. An empty `ids` slice is trivially
    /// in scope.
    async fn all_in_org(
        &self,
        sql: &'static str,
        ids: &[Uuid],
        org_id: Uuid,
    ) -> Result<bool, SqlxError> {
        let mut unique = ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        if unique.is_empty() {
            return Ok(true);
        }
        let expected = unique.len() as i64;
        let found: i64 = sqlx::query_scalar(sql)
            .bind(unique)
            .bind(org_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(found == expected)
    }

    /// Get a financial account by ID.
    pub async fn get_account(&self, id: Uuid) -> Result<Option<FinancialAccount>, SqlxError> {
        sqlx::query_as::<_, FinancialAccount>("SELECT * FROM financial_accounts WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Get financial account with recent transactions.
    pub async fn get_account_with_transactions(
        &self,
        id: Uuid,
        limit: i64,
    ) -> Result<Option<FinancialAccountResponse>, SqlxError> {
        let account = self.get_account(id).await?;

        if let Some(account) = account {
            let recent_transactions = sqlx::query_as::<_, AccountTransaction>(
                r#"
                SELECT * FROM account_transactions
                WHERE account_id = $1
                ORDER BY transaction_date DESC, created_at DESC
                LIMIT $2
                "#,
            )
            .bind(id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;

            Ok(Some(FinancialAccountResponse {
                account,
                recent_transactions,
            }))
        } else {
            Ok(None)
        }
    }

    /// List financial accounts for an organization.
    pub async fn list_accounts(
        &self,
        org_id: Uuid,
        building_id: Option<Uuid>,
    ) -> Result<Vec<FinancialAccount>, SqlxError> {
        if let Some(building) = building_id {
            sqlx::query_as::<_, FinancialAccount>(
                r#"
                SELECT * FROM financial_accounts
                WHERE organization_id = $1 AND building_id = $2 AND is_active = true
                ORDER BY name
                "#,
            )
            .bind(org_id)
            .bind(building)
            .fetch_all(&self.pool)
            .await
        } else {
            sqlx::query_as::<_, FinancialAccount>(
                r#"
                SELECT * FROM financial_accounts
                WHERE organization_id = $1 AND is_active = true
                ORDER BY name
                "#,
            )
            .bind(org_id)
            .fetch_all(&self.pool)
            .await
        }
    }

    /// Get the unit ledger account owned by `org_id`.
    pub async fn get_unit_ledger_for_org(
        &self,
        unit_id: Uuid,
        org_id: Uuid,
    ) -> Result<Option<FinancialAccount>, SqlxError> {
        sqlx::query_as::<_, FinancialAccount>(
            r#"
            SELECT * FROM financial_accounts
            WHERE unit_id = $1 AND organization_id = $2 AND account_type = 'unit_ledger'
            ORDER BY created_at ASC
            LIMIT 1
            "#,
        )
        .bind(unit_id)
        .bind(org_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Get unit ledger account.
    pub async fn get_unit_ledger(
        &self,
        unit_id: Uuid,
    ) -> Result<Option<FinancialAccount>, SqlxError> {
        sqlx::query_as::<_, FinancialAccount>(
            r#"
            SELECT * FROM financial_accounts
            WHERE unit_id = $1 AND account_type = 'unit_ledger'
            "#,
        )
        .bind(unit_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Create a transaction.
    pub async fn create_transaction(
        &self,
        user_id: Uuid,
        data: CreateTransaction,
    ) -> Result<AccountTransaction, SqlxError> {
        // Signed change applied to the balance. The new balance is computed
        // by the UPDATE itself (`balance + delta`, row-locked) rather than from
        // a prior SELECT: two concurrent postings used to read the same balance
        // and the later write silently discarded the earlier one.
        let delta = match data.transaction_type {
            TransactionType::Debit => -data.amount,
            TransactionType::Credit => data.amount,
        };

        let transaction_date = data
            .transaction_date
            .unwrap_or_else(|| Utc::now().date_naive());
        let reference_id = Uuid::new_v4();

        // Create transaction and update balance atomically
        let transaction = sqlx::query_as::<_, AccountTransaction>(
            r#"
            WITH balance_update AS (
                UPDATE financial_accounts SET balance = balance + $1 WHERE id = $2
                RETURNING balance
            )
            INSERT INTO account_transactions (
                account_id, amount, transaction_type, category, description,
                reference_id, counterpart_account_id, invoice_id, payment_id,
                balance_after, transaction_date, recorded_by, notes
            )
            SELECT $2, $3, $4, $5, $6, $7, $8, $9, $10, bu.balance, $11, $12, $13
            FROM balance_update bu
            RETURNING *
            "#,
        )
        .bind(delta)
        .bind(data.account_id)
        .bind(data.amount)
        .bind(data.transaction_type)
        .bind(data.category)
        .bind(&data.description)
        .bind(reference_id)
        .bind(data.counterpart_account_id)
        .bind(data.invoice_id)
        .bind(data.payment_id)
        .bind(transaction_date)
        .bind(user_id)
        .bind(&data.notes)
        .fetch_one(&self.pool)
        .await?;

        Ok(transaction)
    }

    /// List transactions for an account.
    pub async fn list_transactions(
        &self,
        account_id: Uuid,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AccountTransaction>, SqlxError> {
        sqlx::query_as::<_, AccountTransaction>(
            r#"
            SELECT * FROM account_transactions
            WHERE account_id = $1
            AND ($2::date IS NULL OR transaction_date >= $2)
            AND ($3::date IS NULL OR transaction_date <= $3)
            ORDER BY transaction_date DESC, created_at DESC
            LIMIT $4 OFFSET $5
            "#,
        )
        .bind(account_id)
        .bind(from)
        .bind(to)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    // ========================================================================
    // FEE SCHEDULES (Story 11.2)
    // ========================================================================

    /// Create a fee schedule.
    pub async fn create_fee_schedule(
        &self,
        org_id: Uuid,
        user_id: Uuid,
        data: CreateFeeSchedule,
    ) -> Result<FeeSchedule, SqlxError> {
        let effective_from = data
            .effective_from
            .unwrap_or_else(|| Utc::now().date_naive());

        sqlx::query_as::<_, FeeSchedule>(
            r#"
            INSERT INTO fee_schedules (
                organization_id, building_id, name, description, amount,
                currency, frequency, unit_filter, billing_day,
                effective_from, effective_to, created_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            RETURNING *
            "#,
        )
        .bind(org_id)
        .bind(data.building_id)
        .bind(&data.name)
        .bind(&data.description)
        .bind(data.amount)
        .bind(&data.currency)
        .bind(data.frequency)
        .bind(&data.unit_filter)
        .bind(data.billing_day)
        .bind(effective_from)
        .bind(data.effective_to)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Get fee schedule by ID.
    pub async fn get_fee_schedule(&self, id: Uuid) -> Result<Option<FeeSchedule>, SqlxError> {
        sqlx::query_as::<_, FeeSchedule>("SELECT * FROM fee_schedules WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// List fee schedules for a building.
    pub async fn list_fee_schedules(
        &self,
        building_id: Uuid,
        active_only: bool,
    ) -> Result<Vec<FeeSchedule>, SqlxError> {
        if active_only {
            sqlx::query_as::<_, FeeSchedule>(
                r#"
                SELECT * FROM fee_schedules
                WHERE building_id = $1 AND is_active = true
                ORDER BY name
                "#,
            )
            .bind(building_id)
            .fetch_all(&self.pool)
            .await
        } else {
            sqlx::query_as::<_, FeeSchedule>(
                r#"
                SELECT * FROM fee_schedules
                WHERE building_id = $1
                ORDER BY name
                "#,
            )
            .bind(building_id)
            .fetch_all(&self.pool)
            .await
        }
    }

    /// Assign fee to unit.
    pub async fn assign_unit_fee(
        &self,
        unit_id: Uuid,
        fee_schedule_id: Uuid,
        override_amount: Option<Decimal>,
        effective_from: NaiveDate,
        effective_to: Option<NaiveDate>,
    ) -> Result<UnitFee, SqlxError> {
        sqlx::query_as::<_, UnitFee>(
            r#"
            INSERT INTO unit_fees (
                unit_id, fee_schedule_id, override_amount,
                effective_from, effective_to
            )
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (unit_id, fee_schedule_id, effective_from)
            DO UPDATE SET
                override_amount = EXCLUDED.override_amount,
                effective_to = EXCLUDED.effective_to,
                updated_at = NOW()
            RETURNING *
            "#,
        )
        .bind(unit_id)
        .bind(fee_schedule_id)
        .bind(override_amount)
        .bind(effective_from)
        .bind(effective_to)
        .fetch_one(&self.pool)
        .await
    }

    /// Get active fees for a unit.
    pub async fn get_unit_fees(
        &self,
        unit_id: Uuid,
        as_of: NaiveDate,
    ) -> Result<Vec<UnitFee>, SqlxError> {
        sqlx::query_as::<_, UnitFee>(
            r#"
            SELECT * FROM unit_fees
            WHERE unit_id = $1
            AND is_active = true
            AND effective_from <= $2
            AND (effective_to IS NULL OR effective_to >= $2)
            "#,
        )
        .bind(unit_id)
        .bind(as_of)
        .fetch_all(&self.pool)
        .await
    }

    // ========================================================================
    // INVOICES (Story 11.3)
    // ========================================================================

    /// Create an invoice with items.
    pub async fn create_invoice(
        &self,
        org_id: Uuid,
        user_id: Uuid,
        data: CreateInvoice,
    ) -> Result<InvoiceResponse, SqlxError> {
        let issue_date = Utc::now().date_naive();

        // Calculate totals with checked arithmetic: quantity/unit_price come
        // from the request, and an unchecked `Decimal` multiply panics on
        // overflow. Handlers pre-validate via `compute_invoice_amounts` and
        // return 400; this is the defensive repo-level guard.
        let amounts = compute_invoice_amounts(&data.items).ok_or_else(|| {
            SqlxError::Protocol("invoice amounts overflow the decimal range".into())
        })?;
        let subtotal = amounts.subtotal;
        let tax_amount = amounts.tax_amount;
        let total = amounts.total;

        // Header and lines are written atomically: a failing line insert used
        // to leave a committed invoice with a full balance and missing lines.
        let mut tx = self.pool.begin().await?;

        // Create invoice with generated invoice number
        let invoice = sqlx::query_as::<_, Invoice>(
            r#"
            INSERT INTO invoices (
                organization_id, unit_id, billing_period_start, billing_period_end,
                issue_date, due_date, subtotal, tax_amount, total, balance_due,
                currency, notes, created_by, invoice_number
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10, $11, $12, generate_invoice_number($1))
            RETURNING *
            "#,
        )
        .bind(org_id)
        .bind(data.unit_id)
        .bind(data.billing_period_start)
        .bind(data.billing_period_end)
        .bind(issue_date)
        .bind(data.due_date)
        .bind(subtotal)
        .bind(tax_amount)
        .bind(total)
        .bind(&data.currency)
        .bind(&data.notes)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;

        // Create invoice items
        let mut items = Vec::new();
        for (idx, (item_data, (item_amount, item_tax))) in
            data.items.into_iter().zip(amounts.lines).enumerate()
        {
            let item = sqlx::query_as::<_, InvoiceItem>(
                r#"
                INSERT INTO invoice_items (
                    invoice_id, description, quantity, unit_price, amount,
                    tax_rate, tax_amount, fee_schedule_id, meter_reading_id, sort_order
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                RETURNING *
                "#,
            )
            .bind(invoice.id)
            .bind(&item_data.description)
            .bind(item_data.quantity)
            .bind(item_data.unit_price)
            .bind(item_amount)
            .bind(item_data.tax_rate)
            .bind(item_tax)
            .bind(item_data.fee_schedule_id)
            .bind(item_data.meter_reading_id)
            .bind(idx as i32)
            .fetch_one(&mut *tx)
            .await?;

            items.push(item);
        }

        tx.commit().await?;

        Ok(InvoiceResponse {
            invoice,
            items,
            payments: vec![],
        })
    }

    /// Get invoice by ID.
    pub async fn get_invoice(&self, id: Uuid) -> Result<Option<Invoice>, SqlxError> {
        sqlx::query_as::<_, Invoice>("SELECT * FROM invoices WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Get invoice with items and payments.
    pub async fn get_invoice_with_details(
        &self,
        id: Uuid,
    ) -> Result<Option<InvoiceResponse>, SqlxError> {
        let invoice = self.get_invoice(id).await?;

        if let Some(invoice) = invoice {
            let items = sqlx::query_as::<_, InvoiceItem>(
                "SELECT * FROM invoice_items WHERE invoice_id = $1 ORDER BY sort_order",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?;

            let payments = sqlx::query_as::<_, PaymentAllocation>(
                "SELECT * FROM payment_allocations WHERE invoice_id = $1 ORDER BY created_at",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?;

            Ok(Some(InvoiceResponse {
                invoice,
                items,
                payments,
            }))
        } else {
            Ok(None)
        }
    }

    /// List invoices for a unit.
    pub async fn list_invoices_for_unit(
        &self,
        unit_id: Uuid,
        status: Option<InvoiceStatus>,
        limit: i64,
        offset: i64,
    ) -> Result<ListInvoicesResponse, SqlxError> {
        let invoices = if let Some(s) = status {
            sqlx::query_as::<_, Invoice>(
                r#"
                SELECT * FROM invoices
                WHERE unit_id = $1 AND status = $2
                ORDER BY issue_date DESC
                LIMIT $3 OFFSET $4
                "#,
            )
            .bind(unit_id)
            .bind(s)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query_as::<_, Invoice>(
                r#"
                SELECT * FROM invoices
                WHERE unit_id = $1
                ORDER BY issue_date DESC
                LIMIT $2 OFFSET $3
                "#,
            )
            .bind(unit_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?
        };

        let total: (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM invoices
            WHERE unit_id = $1 AND ($2::invoice_status IS NULL OR status = $2)
            "#,
        )
        .bind(unit_id)
        .bind(status)
        .fetch_one(&self.pool)
        .await?;

        Ok(ListInvoicesResponse {
            invoices,
            total: total.0,
        })
    }

    /// List invoices for an organization, optionally narrowed to one status
    /// and/or one building (invoices of the building's units).
    pub async fn list_invoices_for_org(
        &self,
        org_id: Uuid,
        status: Option<InvoiceStatus>,
        building_id: Option<Uuid>,
        limit: i64,
        offset: i64,
    ) -> Result<ListInvoicesResponse, SqlxError> {
        let invoices = sqlx::query_as::<_, Invoice>(
            r#"
            SELECT * FROM invoices
            WHERE organization_id = $1
              AND ($2::invoice_status IS NULL OR status = $2)
              AND ($3::uuid IS NULL OR unit_id IN (SELECT id FROM units WHERE building_id = $3))
            ORDER BY issue_date DESC
            LIMIT $4 OFFSET $5
            "#,
        )
        .bind(org_id)
        .bind(status)
        .bind(building_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;

        let total: (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM invoices
            WHERE organization_id = $1
              AND ($2::invoice_status IS NULL OR status = $2)
              AND ($3::uuid IS NULL OR unit_id IN (SELECT id FROM units WHERE building_id = $3))
            "#,
        )
        .bind(org_id)
        .bind(status)
        .bind(building_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(ListInvoicesResponse {
            invoices,
            total: total.0,
        })
    }

    /// Update invoice status.
    pub async fn update_invoice_status(
        &self,
        id: Uuid,
        status: InvoiceStatus,
    ) -> Result<Option<Invoice>, SqlxError> {
        sqlx::query_as::<_, Invoice>(
            r#"
            UPDATE invoices SET status = $2, updated_at = NOW()
            WHERE id = $1
            RETURNING *
            "#,
        )
        .bind(id)
        .bind(status)
        .fetch_optional(&self.pool)
        .await
    }

    /// Mark invoice as sent.
    ///
    /// Only a `draft` transitions to `sent`; re-sending a `sent`/`overdue`
    /// invoice just refreshes `sent_at` and keeps its status. `paid`,
    /// `partial`, `cancelled` and `void` invoices are never touched (returns
    /// `None`), so a send can no longer downgrade a settled invoice.
    pub async fn mark_invoice_sent(&self, id: Uuid) -> Result<Option<Invoice>, SqlxError> {
        sqlx::query_as::<_, Invoice>(
            r#"
            UPDATE invoices
            SET status = CASE WHEN status = 'draft' THEN 'sent'::invoice_status ELSE status END,
                sent_at = NOW(),
                updated_at = NOW()
            WHERE id = $1
              AND status IN ('draft', 'sent', 'overdue')
            RETURNING *
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    // ========================================================================
    // PAYMENTS (Story 11.4)
    // ========================================================================

    /// Record a payment.
    pub async fn record_payment(
        &self,
        org_id: Uuid,
        user_id: Uuid,
        data: RecordPayment,
    ) -> Result<PaymentResponse, SqlxError> {
        let payment_date = data.payment_date.unwrap_or_else(|| Utc::now().date_naive());

        // Atomicity: the payment row, its allocations and the credit-balance
        // upsert land together or not at all — a failure part-way must not leave
        // a committed payment behind (a client retry would record it twice).
        let mut tx = self.pool.begin().await?;

        // Create payment
        let payment = sqlx::query_as::<_, Payment>(
            r#"
            INSERT INTO payments (
                organization_id, unit_id, amount, currency, payment_method,
                status, reference, payment_date, notes, recorded_by
            )
            VALUES ($1, $2, $3, $4, $5, 'completed', $6, $7, $8, $9)
            RETURNING *
            "#,
        )
        .bind(org_id)
        .bind(data.unit_id)
        .bind(data.amount)
        .bind(&data.currency)
        .bind(data.payment_method)
        .bind(&data.reference)
        .bind(payment_date)
        .bind(&data.notes)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;

        // Allocate to invoices
        let mut allocations = Vec::new();
        let mut remaining = data.amount;

        if data.invoice_ids.is_empty() {
            // Auto-allocate to oldest unpaid invoices
            let unpaid_invoices = sqlx::query_as::<_, Invoice>(
                r#"
                SELECT * FROM invoices
                WHERE unit_id = $1 AND organization_id = $2 AND balance_due > 0
                  AND status NOT IN ('cancelled', 'void')
                ORDER BY due_date ASC
                FOR UPDATE
                "#,
            )
            .bind(data.unit_id)
            .bind(org_id)
            .fetch_all(&mut *tx)
            .await?;

            for invoice in unpaid_invoices {
                if remaining <= Decimal::ZERO {
                    break;
                }

                let allocation_amount = remaining.min(invoice.balance_due);
                remaining -= allocation_amount;

                let allocation =
                    Self::allocate_payment(&mut tx, payment.id, invoice.id, allocation_amount)
                        .await?;
                allocations.push(allocation);
            }
        } else {
            // Allocate to specified invoices. Duplicate ids are skipped (order
            // preserved): a second allocation for the same (payment, invoice)
            // pair would violate UNIQUE(payment_id, invoice_id).
            let mut seen = std::collections::HashSet::new();
            for invoice_id in data.invoice_ids {
                if remaining <= Decimal::ZERO {
                    break;
                }
                if !seen.insert(invoice_id) {
                    continue;
                }

                // Only invoices of the payment's own organization can be
                // settled by it; foreign ids are skipped.
                let invoice = sqlx::query_as::<_, Invoice>(
                    "SELECT * FROM invoices WHERE id = $1 AND organization_id = $2 \
                     AND status NOT IN ('cancelled', 'void') FOR UPDATE",
                )
                .bind(invoice_id)
                .bind(org_id)
                .fetch_optional(&mut *tx)
                .await?;
                if let Some(invoice) = invoice {
                    // Nothing is owed: skip rather than insert a zero allocation.
                    if invoice.balance_due <= Decimal::ZERO {
                        continue;
                    }
                    let allocation_amount = remaining.min(invoice.balance_due);
                    remaining -= allocation_amount;

                    let allocation =
                        Self::allocate_payment(&mut tx, payment.id, invoice_id, allocation_amount)
                            .await?;
                    allocations.push(allocation);
                }
            }
        }

        // If there's remaining amount, add to credit balance
        if remaining > Decimal::ZERO {
            Self::add_credit_balance(&mut tx, data.unit_id, remaining, &data.currency).await?;
        }

        tx.commit().await?;

        Ok(PaymentResponse {
            payment,
            allocations,
        })
    }

    /// Allocate payment to invoice.
    async fn allocate_payment(
        conn: &mut PgConnection,
        payment_id: Uuid,
        invoice_id: Uuid,
        amount: Decimal,
    ) -> Result<PaymentAllocation, SqlxError> {
        // Create allocation
        let allocation = sqlx::query_as::<_, PaymentAllocation>(
            r#"
            INSERT INTO payment_allocations (payment_id, invoice_id, amount)
            VALUES ($1, $2, $3)
            RETURNING *
            "#,
        )
        .bind(payment_id)
        .bind(invoice_id)
        .bind(amount)
        .fetch_one(&mut *conn)
        .await?;

        // The invoice's amount_paid / balance_due / status are recomputed from the
        // sum of allocations by the `update_invoice_on_allocation` trigger. A manual
        // `balance_due = balance_due - amount` update here double-counts the
        // allocation (the balance goes negative) — so it is intentionally omitted.
        Ok(allocation)
    }

    /// Add credit balance to unit.
    async fn add_credit_balance(
        conn: &mut PgConnection,
        unit_id: Uuid,
        amount: Decimal,
        currency: &str,
    ) -> Result<UnitCreditBalance, SqlxError> {
        sqlx::query_as::<_, UnitCreditBalance>(
            r#"
            INSERT INTO unit_credit_balances (unit_id, balance, currency)
            VALUES ($1, $2, $3)
            ON CONFLICT (unit_id) DO UPDATE
            SET balance = unit_credit_balances.balance + EXCLUDED.balance,
                updated_at = NOW()
            RETURNING *
            "#,
        )
        .bind(unit_id)
        .bind(amount)
        .bind(currency)
        .fetch_one(&mut *conn)
        .await
    }

    /// Consume unit credit: a payment's unallocated remainder is exactly what
    /// `record_payment` parked on `unit_credit_balances`, so when that remainder
    /// is later allocated to an invoice (manual match / auto-match) the credit
    /// must be reduced by the same amount, or the overpayment is counted twice
    /// (once as credit, once as an invoice settlement). Clamped at zero.
    async fn consume_credit_balance(
        conn: &mut PgConnection,
        unit_id: Uuid,
        amount: Decimal,
    ) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE unit_credit_balances
            SET balance = GREATEST(balance - $2, 0),
                updated_at = NOW()
            WHERE unit_id = $1
            "#,
        )
        .bind(unit_id)
        .bind(amount)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Upsert an allocation for a (payment, invoice) pair. A pair may already
    /// hold a partial allocation (UNIQUE(payment_id, invoice_id)); allocating
    /// to it again adds to the existing row instead of failing with a unique
    /// violation. The `update_invoice_on_allocation` trigger fires on INSERT
    /// and UPDATE and recomputes the invoice from SUM(amount).
    async fn upsert_allocation(
        conn: &mut PgConnection,
        payment_id: Uuid,
        invoice_id: Uuid,
        amount: Decimal,
    ) -> Result<PaymentAllocation, SqlxError> {
        sqlx::query_as::<_, PaymentAllocation>(
            r#"
            INSERT INTO payment_allocations (payment_id, invoice_id, amount)
            VALUES ($1, $2, $3)
            ON CONFLICT (payment_id, invoice_id) DO UPDATE
            SET amount = payment_allocations.amount + EXCLUDED.amount
            RETURNING *
            "#,
        )
        .bind(payment_id)
        .bind(invoice_id)
        .bind(amount)
        .fetch_one(&mut *conn)
        .await
    }

    /// Get payment by ID.
    pub async fn get_payment(&self, id: Uuid) -> Result<Option<Payment>, SqlxError> {
        sqlx::query_as::<_, Payment>("SELECT * FROM payments WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Get payment with allocations.
    pub async fn get_payment_with_allocations(
        &self,
        id: Uuid,
    ) -> Result<Option<PaymentResponse>, SqlxError> {
        let payment = self.get_payment(id).await?;

        if let Some(payment) = payment {
            let allocations = sqlx::query_as::<_, PaymentAllocation>(
                "SELECT * FROM payment_allocations WHERE payment_id = $1",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?;

            Ok(Some(PaymentResponse {
                payment,
                allocations,
            }))
        } else {
            Ok(None)
        }
    }

    /// List payments for a unit.
    pub async fn list_payments_for_unit(
        &self,
        unit_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Payment>, SqlxError> {
        sqlx::query_as::<_, Payment>(
            r#"
            SELECT * FROM payments
            WHERE unit_id = $1
            ORDER BY payment_date DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(unit_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    // ------------------------------------------------------------------------
    // Org-wide payment management (Story 11.4 — Payment Management page).
    //
    // The page needs an org-scoped view of all payments plus reconciliation
    // (which payments are still unallocated, allocate one to an invoice, and a
    // bulk auto-match). Every query is scoped on `organization_id` so a payment
    // or invoice from another org is never touched.
    // ------------------------------------------------------------------------

    /// List all payments for an organization, newest first, optionally filtered
    /// by status (compared as text to avoid enum-encode pitfalls).
    pub async fn list_payments(
        &self,
        organization_id: Uuid,
        filter: &PaymentListFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Payment>, SqlxError> {
        sqlx::query_as::<_, Payment>(
            r#"
            SELECT * FROM payments
            WHERE organization_id = $1
              AND ($2::text IS NULL OR status::text = $2)
              AND ($3::uuid IS NULL OR unit_id IN (SELECT id FROM units WHERE building_id = $3))
              AND ($4::date IS NULL OR payment_date >= $4)
              AND ($5::date IS NULL OR payment_date <= $5)
            ORDER BY payment_date DESC, created_at DESC
            LIMIT $6 OFFSET $7
            "#,
        )
        .bind(organization_id)
        .bind(&filter.status)
        .bind(filter.building_id)
        .bind(filter.from_date)
        .bind(filter.to_date)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    /// Count payments for an organization (matching the same status filter as
    /// [`list_payments`](Self::list_payments)) so paginated routes can report a
    /// true total instead of the current page's length.
    pub async fn count_payments(
        &self,
        organization_id: Uuid,
        filter: &PaymentListFilter,
    ) -> Result<i64, SqlxError> {
        sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COUNT(*) FROM payments
            WHERE organization_id = $1
              AND ($2::text IS NULL OR status::text = $2)
              AND ($3::uuid IS NULL OR unit_id IN (SELECT id FROM units WHERE building_id = $3))
              AND ($4::date IS NULL OR payment_date >= $4)
              AND ($5::date IS NULL OR payment_date <= $5)
            "#,
        )
        .bind(organization_id)
        .bind(&filter.status)
        .bind(filter.building_id)
        .bind(filter.from_date)
        .bind(filter.to_date)
        .fetch_one(&self.pool)
        .await
    }

    /// List payments that still have an unallocated balance (sum of their
    /// allocations is less than the payment amount) — the reconciliation queue.
    pub async fn list_unallocated_payments(
        &self,
        organization_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Payment>, SqlxError> {
        sqlx::query_as::<_, Payment>(
            r#"
            SELECT p.*
            FROM payments p
            LEFT JOIN payment_allocations pa ON pa.payment_id = p.id
            WHERE p.organization_id = $1
              AND p.status = 'completed'
            GROUP BY p.id
            HAVING p.amount - COALESCE(SUM(pa.amount), 0) > 0
            ORDER BY p.payment_date DESC, p.created_at DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(organization_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    /// Allocate an already-recorded payment to an invoice (the manual "match"
    /// action). Both the payment and invoice must belong to `organization_id`,
    /// else `Ok(None)` (the route returns 404 — no cross-org leakage). The
    /// allocated amount is clamped to both the payment's remaining unallocated
    /// balance and the invoice's outstanding balance; if nothing can be
    /// allocated, returns `Ok(None)`.
    pub async fn allocate_existing_payment(
        &self,
        organization_id: Uuid,
        payment_id: Uuid,
        invoice_id: Uuid,
        amount: Option<Decimal>,
    ) -> Result<Option<PaymentAllocation>, SqlxError> {
        let mut tx = self.pool.begin().await?;

        // Lock the payment (and invoice) so concurrent allocations serialize
        // and cannot over-allocate the payment's remaining balance.
        let payment = sqlx::query_as::<_, Payment>(
            "SELECT * FROM payments WHERE id = $1 AND organization_id = $2 \
             AND status = 'completed' FOR UPDATE",
        )
        .bind(payment_id)
        .bind(organization_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(payment) = payment else {
            return Ok(None);
        };

        let invoice = sqlx::query_as::<_, Invoice>(
            "SELECT * FROM invoices WHERE id = $1 AND organization_id = $2 \
             AND status NOT IN ('cancelled', 'void') FOR UPDATE",
        )
        .bind(invoice_id)
        .bind(organization_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(invoice) = invoice else {
            return Ok(None);
        };

        let allocated: Decimal = sqlx::query_scalar(
            "SELECT COALESCE(SUM(amount), 0) FROM payment_allocations WHERE payment_id = $1",
        )
        .bind(payment_id)
        .fetch_one(&mut *tx)
        .await?;
        let payment_remaining = payment.amount - allocated;

        let requested = amount.unwrap_or(payment_remaining);
        let to_allocate = requested.min(payment_remaining).min(invoice.balance_due);
        if to_allocate <= Decimal::ZERO {
            return Ok(None);
        }

        // Inserting the allocation is sufficient: the `update_invoice_on_allocation`
        // trigger recomputes the invoice's amount_paid / balance_due / status from
        // the sum of allocations. Do NOT also update the invoice here or the
        // balance is decremented twice. Upsert: the pair may already hold a
        // partial allocation (UNIQUE(payment_id, invoice_id)).
        let allocation =
            Self::upsert_allocation(&mut tx, payment_id, invoice_id, to_allocate).await?;
        // The allocated remainder was parked as unit credit by record_payment.
        Self::consume_credit_balance(&mut tx, payment.unit_id, to_allocate).await?;

        tx.commit().await?;
        Ok(Some(allocation))
    }

    /// Bulk auto-match: for every payment in the org with an unallocated
    /// balance, allocate it (oldest-due first) against that unit's outstanding
    /// invoices — the same oldest-first rule [`record_payment`](Self::record_payment)
    /// applies at record time. Returns the number of allocations created.
    pub async fn auto_match_payments(&self, organization_id: Uuid) -> Result<u64, SqlxError> {
        let mut tx = self.pool.begin().await?;

        let payments = sqlx::query_as::<_, Payment>(
            r#"
            SELECT p.*
            FROM payments p
            LEFT JOIN payment_allocations pa ON pa.payment_id = p.id
            WHERE p.organization_id = $1
              AND p.status = 'completed'
            GROUP BY p.id
            HAVING p.amount - COALESCE(SUM(pa.amount), 0) > 0
            ORDER BY p.payment_date ASC
            "#,
        )
        .bind(organization_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut created: u64 = 0;
        for payment in payments {
            // Lock the payment row (FOR UPDATE cannot be combined with the
            // GROUP BY above) before recomputing its remainder, so concurrent
            // allocations cannot over-allocate it.
            sqlx::query("SELECT id FROM payments WHERE id = $1 FOR UPDATE")
                .bind(payment.id)
                .execute(&mut *tx)
                .await?;
            let allocated: Decimal = sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount), 0) FROM payment_allocations WHERE payment_id = $1",
            )
            .bind(payment.id)
            .fetch_one(&mut *tx)
            .await?;
            let mut remaining = payment.amount - allocated;
            if remaining <= Decimal::ZERO {
                continue;
            }

            let invoices = sqlx::query_as::<_, Invoice>(
                r#"
                SELECT * FROM invoices
                WHERE unit_id = $1 AND organization_id = $2 AND balance_due > 0
                  AND status NOT IN ('cancelled', 'void')
                ORDER BY due_date ASC, created_at ASC
                FOR UPDATE
                "#,
            )
            .bind(payment.unit_id)
            .bind(organization_id)
            .fetch_all(&mut *tx)
            .await?;

            for invoice in invoices {
                if remaining <= Decimal::ZERO {
                    break;
                }
                let to_allocate = remaining.min(invoice.balance_due);
                if to_allocate <= Decimal::ZERO {
                    continue;
                }
                // The `update_invoice_on_allocation` trigger updates the invoice
                // balance/status; upserting the allocation is all that's needed
                // (the pair may already hold a partial manual allocation).
                Self::upsert_allocation(&mut tx, payment.id, invoice.id, to_allocate).await?;
                // The allocated remainder was parked as unit credit by
                // record_payment; consume it so it is not counted twice.
                Self::consume_credit_balance(&mut tx, payment.unit_id, to_allocate).await?;
                remaining -= to_allocate;
                created += 1;
            }
        }

        tx.commit().await?;
        Ok(created)
    }

    // ========================================================================
    // ONLINE PAYMENTS (Story 11.5)
    // ========================================================================

    /// Create online payment session.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_payment_session(
        &self,
        org_id: Uuid,
        invoice_id: Uuid,
        provider: &str,
        session_id: &str,
        checkout_url: &str,
        amount: Decimal,
        currency: &str,
    ) -> Result<OnlinePaymentSession, SqlxError> {
        sqlx::query_as::<_, OnlinePaymentSession>(
            r#"
            INSERT INTO online_payment_sessions (
                organization_id, invoice_id, provider, session_id,
                checkout_url, amount, currency, status, expires_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', NOW() + INTERVAL '1 hour')
            RETURNING *
            "#,
        )
        .bind(org_id)
        .bind(invoice_id)
        .bind(provider)
        .bind(session_id)
        .bind(checkout_url)
        .bind(amount)
        .bind(currency)
        .fetch_one(&self.pool)
        .await
    }

    /// Get payment session by provider session ID.
    pub async fn get_payment_session_by_provider_id(
        &self,
        provider_session_id: &str,
    ) -> Result<Option<OnlinePaymentSession>, SqlxError> {
        sqlx::query_as::<_, OnlinePaymentSession>(
            "SELECT * FROM online_payment_sessions WHERE session_id = $1",
        )
        .bind(provider_session_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Record a payment-webhook dead-letter (#3284).
    ///
    /// Durable, in-house store for a verified Stripe paid-webhook delivery that
    /// cannot be settled server-side (its session references a missing invoice,
    /// or the invoice load errored). The handler persists the raw signed event
    /// here BEFORE still returning 5xx, so a collected payment is recorded even
    /// if Stripe eventually stops retrying.
    ///
    /// Idempotent on `(provider, provider_session_id)`: Stripe redelivers the
    /// same event repeatedly while operators reconcile, so a redelivery bumps
    /// `attempts` and refreshes the raw payload rather than inserting a
    /// duplicate row. Resolution columns are left untouched on conflict.
    pub async fn record_payment_webhook_dead_letter(
        &self,
        input: &NewPaymentWebhookDeadLetter<'_>,
    ) -> Result<PaymentWebhookDeadLetter, SqlxError> {
        sqlx::query_as::<_, PaymentWebhookDeadLetter>(
            r#"
            INSERT INTO payment_webhook_dead_letters (
                organization_id, provider, provider_session_id, invoice_id,
                event_type, failure_reason, raw_event, signature
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (provider, provider_session_id) DO UPDATE
            SET attempts = payment_webhook_dead_letters.attempts + 1,
                invoice_id = EXCLUDED.invoice_id,
                event_type = EXCLUDED.event_type,
                failure_reason = EXCLUDED.failure_reason,
                raw_event = EXCLUDED.raw_event,
                signature = EXCLUDED.signature,
                updated_at = NOW()
            RETURNING *
            "#,
        )
        .bind(input.organization_id)
        .bind(input.provider)
        .bind(input.provider_session_id)
        .bind(input.invoice_id)
        .bind(input.event_type)
        .bind(input.failure_reason)
        .bind(input.raw_event)
        .bind(input.signature)
        .fetch_one(&self.pool)
        .await
    }

    /// Update payment session status.
    pub async fn update_payment_session_status(
        &self,
        id: Uuid,
        status: &str,
        payment_id: Option<Uuid>,
        error_message: Option<&str>,
    ) -> Result<Option<OnlinePaymentSession>, SqlxError> {
        sqlx::query_as::<_, OnlinePaymentSession>(
            r#"
            UPDATE online_payment_sessions
            SET status = $2, payment_id = $3, error_message = $4, updated_at = NOW()
            WHERE id = $1
            RETURNING *
            "#,
        )
        .bind(id)
        .bind(status)
        .bind(payment_id)
        .bind(error_message)
        .fetch_optional(&self.pool)
        .await
    }

    /// Settle an invoice from a confirmed online-gateway payment (Story 11.5).
    ///
    /// Runs in one transaction so a webhook delivery either fully settles or
    /// not at all:
    ///   1. inserts a `payments` row (`payment_method = 'online'`,
    ///      `recorded_by = NULL` — the payer is the gateway, not an internal
    ///      user; `external_reference` = the gateway transaction id),
    ///   2. allocates it to `invoice` (capped at the invoice's `balance_due`),
    ///   3. links the payment back to the originating `online_payment_sessions`
    ///      row and marks the session `completed`.
    ///
    /// The `update_invoice_on_allocation` trigger recomputes the invoice's
    /// `amount_paid`/`balance_due`/`status`, so a fully-covered invoice
    /// transitions to `paid` automatically.
    ///
    /// **Idempotency is enforced atomically**: the first statement in the tx
    /// is a conditional `UPDATE … WHERE status <> 'completed'` that claims the
    /// session row. Stripe is at-least-once and does not serialize deliveries,
    /// so two concurrent duplicates can both pass a pre-tx status read; the
    /// conditional UPDATE row-locks the session, so the loser observes
    /// `rows_affected() == 0` and returns `Ok(None)` (a safe no-op) instead of
    /// inserting a second payment + allocation. Returns `Ok(Some(payment))`
    /// for the delivery that actually settles.
    pub async fn settle_invoice_from_gateway(
        &self,
        session: &OnlinePaymentSession,
        invoice: &Invoice,
        gateway_reference: &str,
    ) -> Result<Option<Payment>, SqlxError> {
        let mut tx = self.pool.begin().await?;

        // Atomic idempotency claim. Only the first concurrent delivery flips
        // the row from a non-`completed` state; the conditional predicate
        // row-locks the session so duplicates serialize behind this tx and
        // then no-op. Bail before touching `payments` if we lost the race.
        let claim = sqlx::query(
            r#"
            UPDATE online_payment_sessions
            SET status = 'completed', updated_at = NOW()
            WHERE id = $1 AND status <> 'completed'
            "#,
        )
        .bind(session.id)
        .execute(&mut *tx)
        .await?;

        if claim.rows_affected() == 0 {
            // Another delivery already settled this session — safe no-op.
            tx.rollback().await?;
            return Ok(None);
        }

        let payment = sqlx::query_as::<_, Payment>(
            r#"
            INSERT INTO payments (
                organization_id, unit_id, amount, currency, payment_method,
                status, reference, external_reference, recorded_by
            )
            VALUES ($1, $2, $3, $4, 'online', 'completed', $5, $6, NULL)
            RETURNING *
            "#,
        )
        .bind(session.organization_id)
        .bind(invoice.unit_id)
        .bind(session.amount)
        .bind(&session.currency)
        .bind(&session.session_id)
        .bind(gateway_reference)
        .fetch_one(&mut *tx)
        .await?;

        // Re-read the balance under a row lock: `invoice` was loaded before
        // this transaction, so a manual payment recorded in between would make
        // the stale `balance_due` over-allocate (negative balance). Whatever the
        // invoice no longer owes is kept as unit credit instead of vanishing.
        let balance_due: Decimal =
            sqlx::query_scalar("SELECT balance_due FROM invoices WHERE id = $1 FOR UPDATE")
                .bind(invoice.id)
                .fetch_one(&mut *tx)
                .await?;
        let allocation_amount = session.amount.min(balance_due).max(Decimal::ZERO);
        if allocation_amount > Decimal::ZERO {
            sqlx::query(
                r#"
                INSERT INTO payment_allocations (payment_id, invoice_id, amount)
                VALUES ($1, $2, $3)
                "#,
            )
            .bind(payment.id)
            .bind(invoice.id)
            .bind(allocation_amount)
            .execute(&mut *tx)
            .await?;
        }
        let surplus = session.amount - allocation_amount;
        if surplus > Decimal::ZERO {
            Self::add_credit_balance(&mut tx, invoice.unit_id, surplus, &session.currency).await?;
        }

        // Status was already set to 'completed' by the atomic claim above; here
        // we only link the freshly-recorded payment back to the session.
        sqlx::query(
            r#"
            UPDATE online_payment_sessions
            SET payment_id = $2, updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(session.id)
        .bind(payment.id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(Some(payment))
    }

    // ========================================================================
    // REMINDERS (Story 11.6)
    // ========================================================================

    /// Get reminder schedules for organization.
    pub async fn get_reminder_schedules(
        &self,
        org_id: Uuid,
    ) -> Result<Vec<ReminderSchedule>, SqlxError> {
        sqlx::query_as::<_, ReminderSchedule>(
            r#"
            SELECT * FROM reminder_schedules
            WHERE organization_id = $1 AND is_active = true
            ORDER BY COALESCE(days_before_due, 0) DESC, COALESCE(days_after_due, 0) ASC
            "#,
        )
        .bind(org_id)
        .fetch_all(&self.pool)
        .await
    }

    /// Get late fee config for organization.
    pub async fn get_late_fee_config(
        &self,
        org_id: Uuid,
    ) -> Result<Option<LateFeeConfig>, SqlxError> {
        sqlx::query_as::<_, LateFeeConfig>(
            "SELECT * FROM late_fee_configs WHERE organization_id = $1",
        )
        .bind(org_id)
        .fetch_optional(&self.pool)
        .await
    }

    /// Get overdue invoices, optionally limited to units of one building.
    pub async fn get_overdue_invoices(
        &self,
        org_id: Uuid,
        building_id: Option<Uuid>,
    ) -> Result<Vec<Invoice>, SqlxError> {
        sqlx::query_as::<_, Invoice>(
            r#"
            SELECT * FROM invoices
            WHERE organization_id = $1
            AND status IN ('sent', 'partial', 'overdue')
            AND due_date < CURRENT_DATE
            AND balance_due > 0
            AND ($2::uuid IS NULL OR unit_id IN (SELECT id FROM units WHERE building_id = $2))
            ORDER BY due_date ASC
            "#,
        )
        .bind(org_id)
        .bind(building_id)
        .fetch_all(&self.pool)
        .await
    }

    // ========================================================================
    // REPORTS (Story 11.7)
    // ========================================================================

    /// Generate accounts receivable aging report.
    pub async fn get_ar_aging_report(
        &self,
        org_id: Uuid,
        building_id: Option<Uuid>,
    ) -> Result<AccountsReceivableReport, SqlxError> {
        let as_of_date = Utc::now().date_naive();

        // Using a raw query for the aging calculation
        let entries = sqlx::query_as::<_, ARReportEntry>(
            r#"
            SELECT
                u.id as unit_id,
                u.designation,
                COALESCE(SUM(CASE WHEN i.due_date >= $3 THEN i.balance_due ELSE 0 END), 0) as current,
                COALESCE(SUM(CASE WHEN i.due_date < $3 AND i.due_date >= $3 - INTERVAL '30 days' THEN i.balance_due ELSE 0 END), 0) as days_30,
                COALESCE(SUM(CASE WHEN i.due_date < $3 - INTERVAL '30 days' AND i.due_date >= $3 - INTERVAL '60 days' THEN i.balance_due ELSE 0 END), 0) as days_60,
                COALESCE(SUM(CASE WHEN i.due_date < $3 - INTERVAL '60 days' THEN i.balance_due ELSE 0 END), 0) as days_90_plus,
                COALESCE(SUM(i.balance_due), 0) as total
            FROM units u
            JOIN buildings b ON u.building_id = b.id
            LEFT JOIN invoices i ON i.unit_id = u.id AND i.balance_due > 0
                AND i.organization_id = $1
                AND i.status NOT IN ('cancelled', 'void')
            WHERE b.organization_id = $1
            AND ($2::uuid IS NULL OR b.id = $2)
            GROUP BY u.id, u.designation
            HAVING COALESCE(SUM(i.balance_due), 0) > 0
            ORDER BY total DESC
            "#,
        )
        .bind(org_id)
        .bind(building_id)
        .bind(as_of_date)
        .fetch_all(&self.pool)
        .await?;

        // Calculate totals
        let mut totals = ARReportTotals {
            current: Decimal::ZERO,
            days_30: Decimal::ZERO,
            days_60: Decimal::ZERO,
            days_90_plus: Decimal::ZERO,
            total: Decimal::ZERO,
        };

        for entry in &entries {
            totals.current += entry.current;
            totals.days_30 += entry.days_30;
            totals.days_60 += entry.days_60;
            totals.days_90_plus += entry.days_90_plus;
            totals.total += entry.total;
        }

        Ok(AccountsReceivableReport {
            as_of_date,
            entries,
            totals,
        })
    }

    /// Income statement: revenue vs expenses from account_transactions over a date range.
    pub async fn get_income_statement(
        &self,
        org_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<crate::models::financial::IncomeStatement, SqlxError> {
        use crate::models::financial::{IncomeStatement, IncomeStatementLine};

        let revenue_rows = sqlx::query_as::<_, IncomeStatementLine>(
            r#"
            SELECT category::text AS category,
                   COALESCE(SUM(amount), 0) AS amount
            FROM account_transactions at_
            JOIN financial_accounts fa ON fa.id = at_.account_id
            WHERE fa.organization_id = $1
              AND at_.transaction_type = 'credit'
              AND at_.transaction_date >= $2
              AND at_.transaction_date <= $3
            GROUP BY category
            ORDER BY amount DESC
            "#,
        )
        .bind(org_id)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;

        let expense_rows = sqlx::query_as::<_, IncomeStatementLine>(
            r#"
            SELECT category::text AS category,
                   COALESCE(SUM(amount), 0) AS amount
            FROM account_transactions at_
            JOIN financial_accounts fa ON fa.id = at_.account_id
            WHERE fa.organization_id = $1
              AND at_.transaction_type = 'debit'
              AND at_.transaction_date >= $2
              AND at_.transaction_date <= $3
            GROUP BY category
            ORDER BY amount DESC
            "#,
        )
        .bind(org_id)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;

        let total_revenue = revenue_rows.iter().map(|r| r.amount).sum();
        let total_expenses = expense_rows.iter().map(|r| r.amount).sum();
        let net_income = total_revenue - total_expenses;

        Ok(IncomeStatement {
            from_date: from,
            to_date: to,
            revenue: revenue_rows,
            expenses: expense_rows,
            total_revenue,
            total_expenses,
            net_income,
        })
    }

    /// Balance sheet snapshot: all account balances as of a date.
    pub async fn get_balance_sheet(
        &self,
        org_id: Uuid,
        as_of: NaiveDate,
    ) -> Result<crate::models::financial::BalanceSheetReport, SqlxError> {
        use crate::models::financial::{BalanceSheetLine, BalanceSheetReport};

        let accounts = sqlx::query_as::<_, BalanceSheetLine>(
            r#"
            SELECT fa.id AS account_id,
                   fa.name AS account_name,
                   fa.account_type::text AS account_type,
                   fa.opening_balance
                   + COALESCE(SUM(CASE WHEN at_.transaction_type = 'credit' THEN at_.amount ELSE 0 END), 0)
                   - COALESCE(SUM(CASE WHEN at_.transaction_type = 'debit'  THEN at_.amount ELSE 0 END), 0)
                   AS balance
            FROM financial_accounts fa
            LEFT JOIN account_transactions at_
                   ON at_.account_id = fa.id AND at_.transaction_date <= $2
            WHERE fa.organization_id = $1
              AND fa.is_active = true
            GROUP BY fa.id, fa.name, fa.account_type, fa.opening_balance
            ORDER BY fa.account_type, fa.name
            "#,
        )
        .bind(org_id)
        .bind(as_of)
        .fetch_all(&self.pool)
        .await?;

        let total_assets: Decimal = accounts
            .iter()
            .filter(|a| a.balance > Decimal::ZERO)
            .map(|a| a.balance)
            .sum();
        let total_liabilities: Decimal = accounts
            .iter()
            .filter(|a| a.balance < Decimal::ZERO)
            .map(|a| a.balance.abs())
            .sum();
        let net_equity = total_assets - total_liabilities;

        Ok(BalanceSheetReport {
            as_of_date: as_of,
            accounts,
            total_assets,
            total_liabilities,
            net_equity,
        })
    }

    /// Cash flow report: inflows vs outflows for a date range.
    pub async fn get_cash_flow(
        &self,
        org_id: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<crate::models::financial::CashFlowReport, SqlxError> {
        use crate::models::financial::{CashFlowLine, CashFlowReport};

        let inflow_rows = sqlx::query_as::<_, CashFlowLine>(
            r#"
            SELECT category::text AS category,
                   COALESCE(SUM(amount), 0) AS amount
            FROM account_transactions at_
            JOIN financial_accounts fa ON fa.id = at_.account_id
            WHERE fa.organization_id = $1
              AND at_.transaction_type = 'credit'
              AND at_.transaction_date >= $2
              AND at_.transaction_date <= $3
            GROUP BY category
            ORDER BY amount DESC
            "#,
        )
        .bind(org_id)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;

        let outflow_rows = sqlx::query_as::<_, CashFlowLine>(
            r#"
            SELECT category::text AS category,
                   COALESCE(SUM(amount), 0) AS amount
            FROM account_transactions at_
            JOIN financial_accounts fa ON fa.id = at_.account_id
            WHERE fa.organization_id = $1
              AND at_.transaction_type = 'debit'
              AND at_.transaction_date >= $2
              AND at_.transaction_date <= $3
            GROUP BY category
            ORDER BY amount DESC
            "#,
        )
        .bind(org_id)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;

        let total_inflows = inflow_rows.iter().map(|r| r.amount).sum();
        let total_outflows = outflow_rows.iter().map(|r| r.amount).sum();
        let net_cash_flow = total_inflows - total_outflows;

        Ok(CashFlowReport {
            from_date: from,
            to_date: to,
            inflows: inflow_rows,
            outflows: outflow_rows,
            total_inflows,
            total_outflows,
            net_cash_flow,
        })
    }

    // ========================================================================
    // Story 11.6: Scheduler payment reminder & overdue transition helpers
    // ========================================================================

    /// Find all `sent` or `partial` invoices with `due_date` within the next
    /// `days` days, across all organizations. Used by the scheduler reminder
    /// tick.
    ///
    /// **Cross-org by design (#1769 finding-4 / #1790 finding-4):** this runs on
    /// the raw `self.pool` with no `organization_id` predicate and no
    /// `app.current_organization_id` GUC — a deliberate system-level sweep, since
    /// the background scheduler has no single tenant context. The scheduler pool
    /// is the FORCE-RLS-exempt path, so this returns every tenant's due invoices
    /// rather than silently empty. No cross-tenant leak results: the caller fans
    /// notifications out strictly by each invoice's own `unit_id`
    /// (`unit_residents`), never by a client-supplied org. The
    /// `(due_date, status) WHERE balance_due > 0` partial index (migration 00209)
    /// backs the hot predicate.
    ///
    /// The due/overdue boundary is computed with SQL `CURRENT_DATE`
    /// (`make_interval`) rather than `Utc::now()` in Rust so it agrees with the
    /// `update_invoice_payment_status` trigger (migration 00040), which also
    /// keys off `CURRENT_DATE`. This avoids a CET/CEST tenant flipping
    /// due/overdue a day early or late when process TZ and DB TZ differ
    /// (#1769 finding 2). `partial` invoices are included so partially-paid
    /// invoices get an upcoming-due warning before the overdue escalation
    /// (which already covers `partial`) (#1790 finding 2).
    pub async fn find_invoices_due_for_reminder(
        &self,
        days: i64,
    ) -> Result<Vec<Invoice>, SqlxError> {
        sqlx::query_as::<_, Invoice>(
            r#"
            SELECT * FROM invoices
            WHERE status IN ('sent', 'partial')
              AND due_date > CURRENT_DATE
              AND due_date <= CURRENT_DATE + make_interval(days => $1)
              AND balance_due > 0
              -- Persistent dedup (#1790): skip invoices reminded within the last
              -- 24h so a 60s scheduler tick can't re-spam the whole window.
              AND (last_payment_reminder_at IS NULL
                   OR last_payment_reminder_at < NOW() - INTERVAL '24 hours')
            ORDER BY due_date ASC
            "#,
        )
        .bind(days as i32)
        .fetch_all(&self.pool)
        .await
    }

    /// Stamp `last_payment_reminder_at = NOW()` for an invoice after a reminder
    /// has been dispatched, so subsequent scheduler ticks skip it for the dedup
    /// window (#1790). Mirrors the signature-reminder `touch_signer_reminder`.
    pub async fn mark_payment_reminder_sent(&self, invoice_id: Uuid) -> Result<(), SqlxError> {
        sqlx::query("UPDATE invoices SET last_payment_reminder_at = NOW() WHERE id = $1")
            .bind(invoice_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Atomically transitions all `sent` or `partial` invoices whose
    /// `due_date` is strictly before `CURRENT_DATE - grace_period_days` to
    /// status `overdue`. Returns the transitioned invoices so callers can
    /// fire escalation notifications. Safe to call repeatedly (idempotent on
    /// already-overdue rows).
    ///
    /// Like [`find_invoices_due_for_reminder`], this is a deliberate
    /// **cross-org** sweep on the raw `self.pool` (no `organization_id` filter,
    /// RLS-exempt scheduler path); the single `UPDATE ... RETURNING` is atomic
    /// and self-idempotent (a flipped row leaves the `status IN ('sent','partial')`
    /// predicate). Backed by the `(due_date, status) WHERE balance_due > 0`
    /// partial index (migration 00209).
    pub async fn transition_invoices_to_overdue(
        &self,
        grace_period_days: i64,
    ) -> Result<Vec<Invoice>, SqlxError> {
        // Drive the cutoff off SQL `CURRENT_DATE` (matching the
        // `update_invoice_payment_status` trigger in migration 00040) instead of
        // `Utc::now().date_naive()`, so the scheduler and the trigger share one
        // definition of "overdue" regardless of process vs DB timezone (#1769
        // finding 2).
        //
        // R19.3: the flip and the escalation-outbox row are written in ONE
        // statement (data-modifying CTE), so the escalation notification can't
        // be lost if the scheduler fails between committing the status change
        // and dispatching. `reminder_logs` rows with `reminder_type =
        // 'escalation'` and `delivered_at IS NULL AND failed_at IS NULL` are
        // pending; see `find_invoices_pending_overdue_escalation`.
        sqlx::query_as::<_, Invoice>(
            r#"
            WITH flipped AS (
                UPDATE invoices
                SET status = 'overdue', updated_at = NOW()
                WHERE status IN ('sent', 'partial')
                  AND due_date < CURRENT_DATE - make_interval(days => $1)
                  AND balance_due > 0
                RETURNING *
            ), queued AS (
                INSERT INTO reminder_logs (invoice_id, reminder_type, channel)
                SELECT id, 'escalation', 'in_app' FROM flipped
            )
            SELECT * FROM flipped
            "#,
        )
        .bind(grace_period_days as i32)
        .fetch_all(&self.pool)
        .await
    }

    /// Overdue invoices whose escalation notification is still pending (an
    /// undelivered, unfailed `reminder_logs` 'escalation' row written by
    /// [`Self::transition_invoices_to_overdue`]). Rows older than 7 days are
    /// no longer retried. Backs the scheduler's retrying escalation dispatch.
    pub async fn find_invoices_pending_overdue_escalation(
        &self,
    ) -> Result<Vec<Invoice>, SqlxError> {
        sqlx::query_as::<_, Invoice>(
            r#"
            SELECT i.* FROM invoices i
            WHERE i.status = 'overdue'
              AND EXISTS (
                  SELECT 1 FROM reminder_logs r
                  WHERE r.invoice_id = i.id
                    AND r.reminder_type = 'escalation'
                    AND r.delivered_at IS NULL
                    AND r.failed_at IS NULL
                    AND r.sent_at > NOW() - INTERVAL '7 days'
              )
            "#,
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Mark an invoice's pending overdue-escalation outbox row(s) delivered.
    pub async fn mark_overdue_escalation_delivered(
        &self,
        invoice_id: Uuid,
    ) -> Result<(), SqlxError> {
        sqlx::query(
            r#"
            UPDATE reminder_logs SET delivered_at = NOW()
            WHERE invoice_id = $1
              AND reminder_type = 'escalation'
              AND delivered_at IS NULL
              AND failed_at IS NULL
            "#,
        )
        .bind(invoice_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

// Behavioural coverage for the scheduler reminder/overdue helpers lives in the
// DB-backed `backend/crates/db/tests/payment_reminder_dedup_tests.rs`
// (`#[sqlx::test]`): it seeds boundary-date invoices and runs the real repo
// methods — no-double-send after `mark_payment_reminder_sent`, `partial`
// invoices reminded, and both `CURRENT_DATE` boundaries. The earlier in-module
// unit tests were removed (#1769 finding-3 / #1790 finding-5): they re-derived
// the date inequality as local closures and asserted on those, so they passed
// regardless of the shipped SQL and gave false confidence.

#[cfg(test)]
mod invoice_amount_tests {
    use super::*;

    fn item(qty: Decimal, price: Decimal, tax: Option<Decimal>) -> CreateInvoiceItem {
        CreateInvoiceItem {
            description: "x".into(),
            quantity: qty,
            unit_price: price,
            tax_rate: tax,
            fee_schedule_id: None,
            meter_reading_id: None,
        }
    }

    #[test]
    fn computes_lines_and_totals() {
        let a = compute_invoice_amounts(&[
            item(Decimal::from(2), Decimal::from(50), Some(Decimal::from(20))),
            item(Decimal::ONE, Decimal::from(10), None),
        ])
        .unwrap();
        assert_eq!(a.lines[0], (Decimal::from(100), Some(Decimal::from(20))));
        assert_eq!(a.lines[1], (Decimal::from(10), None));
        assert_eq!(a.subtotal, Decimal::from(110));
        assert_eq!(a.tax_amount, Decimal::from(20));
        assert_eq!(a.total, Decimal::from(130));
    }

    #[test]
    fn totals_equal_the_sum_of_rounded_lines() {
        // 3 x 0.335 = 1.005 -> 1.01 per line; unrounded the subtotal would be
        // 2.01 while the two stored lines sum to 2.02.
        let qty = Decimal::from(3);
        let price = Decimal::new(335, 3);
        let a = compute_invoice_amounts(&[
            item(qty, price, Some(Decimal::from(20))),
            item(qty, price, Some(Decimal::from(20))),
        ])
        .unwrap();
        assert_eq!(
            a.lines[0],
            (Decimal::new(101, 2), Some(Decimal::new(20, 2)))
        );
        assert_eq!(a.subtotal, Decimal::new(202, 2));
        assert_eq!(a.tax_amount, Decimal::new(40, 2));
        assert_eq!(a.total, Decimal::new(242, 2));
    }

    #[test]
    fn overflow_returns_none_instead_of_panicking() {
        assert!(compute_invoice_amounts(&[item(Decimal::MAX, Decimal::from(2), None)]).is_none());
        assert!(compute_invoice_amounts(&[
            item(Decimal::MAX, Decimal::ONE, None),
            item(Decimal::MAX, Decimal::ONE, None),
        ])
        .is_none());
    }
}

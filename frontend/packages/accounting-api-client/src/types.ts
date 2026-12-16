/**
 * Hand-typed fallback types for @ppt/accounting-api-client.
 *
 * These mirror the accounting-server REST surface (CONTRACT §5e) and the db
 * models (CONTRACT §6) so accounting-web can typecheck BEFORE the generated
 * hey-api client exists. Phase 2 generates `./generated` from the server's
 * OpenAPI; `src/index.ts` then re-exports the generated types and these become
 * the legacy fallback. Field names follow serde's emitted casing (snake_case,
 * matching the Rust db models).
 *
 * Covers UC-ACC-03 (contacts) and UC-ACC-05 (sales invoicing) — the screens
 * shipped in the MVP.
 */

// ── Shared scalars ──────────────────────────────────────────────────────────
/** ISO-8601 timestamp string (serde RFC3339). */
export type Timestamp = string;
/** Decimal serialized as a string to avoid float precision loss. */
export type DecimalString = string;
export type Uuid = string;

// ── Contacts (UC-ACC-03) ─────────────────────────────────────────────────────
export type ContactKind = 'customer' | 'supplier' | 'both';

/**
 * Contact projection as emitted by accounting-server
 * (`db::models::acc_contacts_ext::AccContactExt`: base `contact` columns plus
 * the 00195 extension columns).
 */
export interface Contact {
  id: Uuid;
  tenant_id: Uuid;
  name: string;
  ico?: string | null;
  dic?: string | null;
  email?: string | null;
  phone?: string | null;
  address?: string | null;
  iban?: string | null;
  created_at: Timestamp;
  updated_at: Timestamp;
  kind: ContactKind;
  is_active: boolean;
  default_currency?: string | null;
  default_price_level?: string | null;
  default_payment_terms_days?: number | null;
  default_discount_pct?: DecimalString | null;
  default_language?: string | null;
  vat_verified_at?: Timestamp | null;
  vat_verified_valid?: boolean | null;
  credit_limit?: DecimalString | null;
  notes?: string | null;
  merged_into_id?: Uuid | null;
}

/**
 * Create/update payload (`routes::contacts::ContactRequest`). `name` and
 * `kind` are required by the server on both POST and PATCH; fields the server
 * does not read (`vat_id`, `is_active`, `notes`) are not part of the payload.
 */
export interface ContactRequest {
  name: string;
  kind: ContactKind;
  ico?: string | null;
  dic?: string | null;
  email?: string | null;
  phone?: string | null;
  address?: string | null;
  iban?: string | null;
  default_currency?: string | null;
  default_price_level?: string | null;
  default_payment_terms_days?: number | null;
  default_language?: string | null;
}

// ── Invoices (UC-ACC-05) ─────────────────────────────────────────────────────
export type InvoiceStatus =
  | 'draft'
  | 'issued'
  | 'sent'
  | 'paid'
  | 'partially_paid'
  | 'overdue'
  | 'cancelled';

export type DocType = 'invoice' | 'proforma' | 'advance' | 'credit_note';

/** Invoice line item (`db::models::accounting::InvoiceItem`). */
export interface InvoiceItem {
  id: Uuid;
  invoice_id: Uuid;
  tenant_id: Uuid;
  description: string;
  qty: DecimalString;
  unit_price: DecimalString;
  vat_rate: DecimalString;
  total_amount: DecimalString;
  base_amount: DecimalString;
  vat_amount: DecimalString;
}

/**
 * Invoice as emitted by accounting-server. List / get / issue return the
 * `AccInvoiceExt` projection (base columns + the 00196 extension columns);
 * create / update / duplicate return the base `Invoice` row, so the extension
 * columns are optional here. `issue_date` / `due_date` are `YYYY-MM-DD`.
 */
export interface Invoice {
  id: Uuid;
  tenant_id: Uuid;
  contact_id: Uuid;
  /** Empty for a draft; the legal number is allocated on issue. */
  number: string;
  issue_date: string;
  due_date: string;
  taxable_supply_date?: string | null;
  currency: string;
  total_amount: DecimalString;
  base_amount: DecimalString;
  vat_amount: DecimalString;
  variable_symbol?: string | null;
  status: InvoiceStatus;
  paid_amount: DecimalString;
  created_at: Timestamp;
  updated_at: Timestamp;
  doc_type?: DocType;
  corrected_invoice_id?: Uuid | null;
  advance_settlement?: DecimalString | null;
  settled_advance_id?: Uuid | null;
  exchange_rate?: DecimalString | null;
  base_currency_amount?: DecimalString | null;
  numbering_series_id?: Uuid | null;
  bank_account_id?: Uuid | null;
}

/** Line payload (`db::models::accounting::CreateInvoiceItem`). */
export interface InvoiceItemInput {
  description: string;
  qty: DecimalString | number;
  unit_price: DecimalString | number;
  vat_rate: DecimalString | number;
  vat_rate_type?: 'zero' | 'reduced' | 'first_reduced' | 'standard' | null;
}

/**
 * Create payload (`db::models::accounting::CreateInvoice`). The server
 * overwrites `tenant_id` (RLS context), `number` (allocated on issue) and
 * `status` (always draft), but `tenant_id` and `number` are non-optional in
 * the request struct, so `useCreateInvoice` fills placeholders when omitted.
 */
export interface CreateInvoice {
  tenant_id?: Uuid;
  contact_id: Uuid;
  number?: string;
  issue_date: string;
  due_date: string;
  taxable_supply_date?: string | null;
  currency: string;
  variable_symbol?: string | null;
  items: InvoiceItemInput[];
  country?: string | null;
}

/** Update payload (`db::models::accounting::UpdateInvoice`); no line items. */
export interface UpdateInvoice {
  contact_id?: Uuid;
  number?: string;
  issue_date?: string;
  due_date?: string;
  taxable_supply_date?: string | null;
  currency?: string;
  variable_symbol?: string | null;
  status?: InvoiceStatus;
  paid_amount?: DecimalString;
}

/**
 * `GET /invoices/{id}` returns the invoice projection only; line items come
 * from `GET /invoices/{id}/items` (`useInvoiceItems`). `items` is kept optional
 * for callers that stitch the two together.
 */
export interface InvoiceWithItems extends Invoice {
  items?: InvoiceItem[];
}

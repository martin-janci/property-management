-- Allow multiple un-numbered drafts / credit notes per company.
--
-- 00184 created `invoice` with a table-level `UNIQUE (tenant_id, number)`.
-- Un-issued documents (drafts from the editor, duplicates, credit notes) are
-- stored with an empty `number` until `issue_invoice` allocates a gapless one,
-- so a second draft in the same company hit `invoice_tenant_id_number_key`
-- and the API returned 500.
--
-- Replace the table constraint with a partial unique index that only covers
-- rows that actually carry a number. Issued numbers stay unique per tenant;
-- any number of drafts may hold '' (or NULL). `number` stays NOT NULL because
-- the Rust models decode it as `String`. No data is changed.

ALTER TABLE invoice DROP CONSTRAINT IF EXISTS invoice_tenant_id_number_key;

CREATE UNIQUE INDEX IF NOT EXISTS uq_invoice_tenant_number
    ON invoice (tenant_id, number)
    WHERE number IS NOT NULL AND number <> '';

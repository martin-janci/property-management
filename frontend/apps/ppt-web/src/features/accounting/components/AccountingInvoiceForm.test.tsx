/**
 * Regression test for AccountingInvoiceForm NaN line-total guard.
 *
 * Clearing the Qty (or Unit Price) number input makes `parseFloat('')` return
 * `NaN`. That `NaN` lands in item state and the old `handleSubmit` guard — which
 * only checks for empty required fields — let it through, so `onSubmit` fired
 * with a NaN quantity and the persisted invoice carried NaN line totals.
 *
 * This test clears the Qty field and submits. It fails on `dev` (onSubmit is
 * called with `qty: NaN`) and passes once the parse is guarded so a non-finite
 * quantity/unit price can never reach `onSubmit`.
 */

import type { AccountingContact, AccountingVatRate } from '@ppt/api-client';
/// <reference types="vitest/globals" />
import { fireEvent, render } from '@testing-library/react';
import {
  AccountingInvoiceForm,
  type InvoiceFormItem,
  resolveVatRate,
} from './AccountingInvoiceForm';

const contacts = [{ id: 'contact-1', name: 'Acme s.r.o.' }] as AccountingContact[];

describe('AccountingInvoiceForm — NaN line-total guard', () => {
  it('never submits a non-finite qty/unitPrice when the qty field is cleared', () => {
    const onSubmit = vi.fn();
    const { container } = render(
      <AccountingInvoiceForm contacts={contacts} onSubmit={onSubmit} onCancel={() => {}} />
    );

    // Fill the required fields so the submit guard does not short-circuit.
    const contactSelect = container.querySelector('select') as HTMLSelectElement;
    fireEvent.change(contactSelect, { target: { value: 'contact-1' } });

    const numberInput = container.querySelector('input[type="text"]') as HTMLInputElement;
    fireEvent.change(numberInput, { target: { value: 'INV-100' } });

    const dateInputs = Array.from(
      container.querySelectorAll('input[type="date"]')
    ) as HTMLInputElement[];
    const dueDate = dateInputs.find((d) => d.value === '') ?? dateInputs[dateInputs.length - 1];
    fireEvent.change(dueDate, { target: { value: '2026-12-31' } });

    // Give the single line item a description so it survives the submit filter.
    const descInput = container.querySelector(
      'input[placeholder="Item description"]'
    ) as HTMLInputElement;
    fireEvent.change(descInput, { target: { value: 'Consulting' } });

    // Clear the Qty field — parseFloat('') === NaN.
    const qtyInput = container.querySelectorAll('input[type="number"]')[0] as HTMLInputElement;
    fireEvent.change(qtyInput, { target: { value: '' } });

    fireEvent.submit(container.querySelector('form') as HTMLFormElement);

    // The guard must ensure no non-finite qty/unitPrice ever reaches onSubmit.
    const nanSubmitted = onSubmit.mock.calls.some(([payload]) =>
      (payload.items as { qty: string; unit_price: string }[]).some(
        (i) => !Number.isFinite(Number(i.qty)) || !Number.isFinite(Number(i.unit_price))
      )
    );
    expect(nanSubmitted).toBe(false);
  });
});

describe('AccountingInvoiceForm — empty line-items guard', () => {
  it('never submits an invoice whose items[] is empty after the description filter', () => {
    const onSubmit = vi.fn();
    const { container, queryByRole } = render(
      <AccountingInvoiceForm contacts={contacts} onSubmit={onSubmit} onCancel={() => {}} />
    );

    // Fill every required header field so the required-fields guard passes.
    const contactSelect = container.querySelector('select') as HTMLSelectElement;
    fireEvent.change(contactSelect, { target: { value: 'contact-1' } });

    const numberInput = container.querySelector('input[type="text"]') as HTMLInputElement;
    fireEvent.change(numberInput, { target: { value: 'INV-300' } });

    const dateInputs = Array.from(
      container.querySelectorAll('input[type="date"]')
    ) as HTMLInputElement[];
    const dueDate = dateInputs.find((d) => d.value === '') ?? dateInputs[dateInputs.length - 1];
    fireEvent.change(dueDate, { target: { value: '2026-12-31' } });

    // Leave the single line item's description blank. `items.length` stays 1
    // (the removeItem floor), but the submit filter drops the blank-description
    // row, so the payload's items[] would be empty. On the pre-fix tree the
    // guard only checked the raw `items.length`, so onSubmit fired with items: [].
    fireEvent.submit(container.querySelector('form') as HTMLFormElement);

    // The guard must block the submit entirely and surface an inline error.
    const emptyItemsSubmitted = onSubmit.mock.calls.some(
      ([payload]) => (payload.items as unknown[]).length === 0
    );
    expect(emptyItemsSubmitted).toBe(false);
    expect(onSubmit).not.toHaveBeenCalled();
    expect(queryByRole('alert')).not.toBeNull();
  });
});

describe('AccountingInvoiceForm — VAT rate payload consistency', () => {
  it('submits item.vatRate matching the country/type-derived rate shown in the UI', () => {
    const onSubmit = vi.fn();
    const { container } = render(
      <AccountingInvoiceForm contacts={contacts} onSubmit={onSubmit} onCancel={() => {}} />
    );

    // Fill required fields so the submit guard does not short-circuit.
    const contactSelect = container.querySelector('select') as HTMLSelectElement;
    fireEvent.change(contactSelect, { target: { value: 'contact-1' } });

    const numberInput = container.querySelector('input[type="text"]') as HTMLInputElement;
    fireEvent.change(numberInput, { target: { value: 'INV-200' } });

    const dateInputs = Array.from(
      container.querySelectorAll('input[type="date"]')
    ) as HTMLInputElement[];
    const dueDate = dateInputs.find((d) => d.value === '') ?? dateInputs[dateInputs.length - 1];
    fireEvent.change(dueDate, { target: { value: '2026-12-31' } });

    const descInput = container.querySelector(
      'input[placeholder="Item description"]'
    ) as HTMLInputElement;
    fireEvent.change(descInput, { target: { value: 'Consulting' } });

    // Switch the VAT country to Slovakia. The single line item keeps its default
    // vatRateType of 'standard', which the UI renders at 20% for SK (21% for CZ).
    const selects = Array.from(container.querySelectorAll('select')) as HTMLSelectElement[];
    const countrySelect = selects.find((s) =>
      Array.from(s.options).some((o) => o.value === 'SK')
    ) as HTMLSelectElement;
    fireEvent.change(countrySelect, { target: { value: 'SK' } });

    fireEvent.submit(container.querySelector('form') as HTMLFormElement);

    // The persisted item.vatRate must equal the rate the UI derived (SK standard = 20),
    // never the stale initial 21. Otherwise the stored invoice drifts from the UI.
    expect(onSubmit).toHaveBeenCalledTimes(1);
    const payload = onSubmit.mock.calls[0][0] as {
      items: { vat_rate: string; vat_rate_type?: string }[];
    };
    expect(payload.items[0].vat_rate).toBe('20');
  });
});

/**
 * Characterization test for the resolveVatRate matrix (code-review: "VAT table
 * drift"). The ppt-web form derives each line's effective VAT percentage from a
 * named rate type + the invoice country. That table MUST mirror the backend's
 * canonical `VatRate` enum (backend/crates/db/src/models/accounting.rs —
 * `cz_percentage()` / `sk_percentage()`):
 *
 *   type           | CZ | SK
 *   -------------- | -- | --
 *   zero           |  0 |  0
 *   reduced        | 10 | 10
 *   first_reduced  | 15 | 10   (SK has no 15% rate)
 *   standard       | 21 | 20
 *   custom (none)  | verbatim user-typed `vatRate`
 *
 * These expectations are pinned to the backend values as of 2026-11-29; the
 * frontend table currently matches (no live drift). If either side changes a
 * rate without the other, this test fails and the drift is caught before a
 * stored invoice diverges from what the user saw.
 */
describe('AccountingInvoiceForm — resolveVatRate matrix pins backend VAT table', () => {
  const item = (vatRateType?: AccountingVatRate, vatRate = 7): InvoiceFormItem => ({
    description: 'x',
    qty: 1,
    unitPrice: 100,
    vatRate,
    vatRateType,
  });

  const cases: {
    type: AccountingVatRate | 'custom';
    cz: number;
    sk: number;
  }[] = [
    { type: 'zero', cz: 0, sk: 0 },
    { type: 'reduced', cz: 10, sk: 10 },
    { type: 'first_reduced', cz: 15, sk: 10 },
    { type: 'standard', cz: 21, sk: 20 },
  ];

  for (const c of cases) {
    it(`${c.type}: CZ=${c.cz}%, SK=${c.sk}%`, () => {
      expect(resolveVatRate(item(c.type as AccountingVatRate), 'CZ')).toBe(c.cz);
      expect(resolveVatRate(item(c.type as AccountingVatRate), 'SK')).toBe(c.sk);
    });
  }

  it('custom (no named type): uses the verbatim user-typed rate, country-independent', () => {
    expect(resolveVatRate(item(undefined, 7), 'CZ')).toBe(7);
    expect(resolveVatRate(item(undefined, 7), 'SK')).toBe(7);
  });
});

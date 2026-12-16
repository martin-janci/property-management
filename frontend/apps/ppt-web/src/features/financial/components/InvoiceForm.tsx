/**
 * InvoiceForm component for creating and editing invoices.
 */

import type { CreateInvoice, CreateInvoiceItem } from '@ppt/api-client';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { formatCurrency } from '../utils/formatting';

interface Unit {
  id: string;
  unit_number: string;
  building_name: string;
}

interface InvoiceFormProps {
  units: Unit[];
  initialData?: Partial<CreateInvoice>;
  onSubmit: (data: CreateInvoice) => void;
  onCancel: () => void;
  isSubmitting?: boolean;
}

interface FormErrors {
  unit_id?: string;
  due_date?: string;
  items?: string;
}

type NumericItemField = 'quantity' | 'unit_price' | 'tax_rate';

/**
 * A line item plus a stable client-side row id. The id keys the editable list
 * so React reconciles rows by identity (not by array position); it is stripped
 * from the payload before submit. Using the array index as the key caused
 * insert/remove to reuse a sibling row's DOM node (focus/selection/node identity
 * followed the slot, not the row).
 */
interface InvoiceFormItem extends CreateInvoiceItem {
  _rowId: string;
  /**
   * The numeric inputs' text exactly as typed. Binding the inputs to the parsed
   * numbers (`value={item.quantity || ''}` + `parseFloat(v) || 1`) rewrote the
   * field while typing: "0" snapped to "1", so a quantity such as 0.5 could
   * only be entered as 1.5, and a cleared field refilled itself.
   */
  _raw: Record<NumericItemField, string>;
}

const numberToText = (value: number | undefined): string =>
  value === undefined || value === null || value === 0 ? '' : String(value);

/** Parse a typed decimal; empty / invalid text is 0. Accepts a decimal comma. */
const parseAmount = (text: string): number => {
  const parsed = Number.parseFloat(text.replace(',', '.'));
  return Number.isFinite(parsed) ? parsed : 0;
};

let rowIdSeq = 0;
const makeRowId = (): string => {
  const g = globalThis as { crypto?: { randomUUID?: () => string } };
  if (typeof g.crypto?.randomUUID === 'function') {
    return g.crypto.randomUUID();
  }
  rowIdSeq += 1;
  return `row-${rowIdSeq}`;
};

const toFormItem = (item: CreateInvoiceItem): InvoiceFormItem => ({
  ...item,
  _rowId: makeRowId(),
  _raw: {
    quantity: numberToText(item.quantity),
    unit_price: numberToText(item.unit_price),
    tax_rate: numberToText(item.tax_rate),
  },
});

export function InvoiceForm({
  units,
  initialData,
  onSubmit,
  onCancel,
  isSubmitting,
}: InvoiceFormProps) {
  const { t } = useTranslation();
  const [unitId, setUnitId] = useState(initialData?.unit_id || '');
  const [billingPeriodStart, setBillingPeriodStart] = useState(
    initialData?.billing_period_start || ''
  );
  const [billingPeriodEnd, setBillingPeriodEnd] = useState(initialData?.billing_period_end || '');
  const [dueDate, setDueDate] = useState(initialData?.due_date || '');
  const [currency, setCurrency] = useState(initialData?.currency || 'EUR');
  const [notes, setNotes] = useState(initialData?.notes || '');
  const [items, setItems] = useState<InvoiceFormItem[]>(() =>
    (initialData?.items ?? [{ description: '', quantity: 1, unit_price: 0 }]).map(toFormItem)
  );
  const [errors, setErrors] = useState<FormErrors>({});

  const validate = (): boolean => {
    const newErrors: FormErrors = {};

    if (!unitId) {
      newErrors.unit_id = t('financial.form.unitRequired');
    }

    if (!dueDate) {
      newErrors.due_date = t('financial.invoiceForm.dueDateRequired');
    }

    const describedItems = items.filter((item) => item.description.trim());
    if (describedItems.length === 0) {
      newErrors.items = t('financial.invoiceForm.itemsRequired');
    } else if (
      describedItems.some(
        (item) => !((item.quantity ?? 0) > 0) || item.unit_price < 0 || (item.tax_rate ?? 0) < 0
      )
    ) {
      newErrors.items = t('financial.invoiceForm.itemAmountsInvalid');
    }

    setErrors(newErrors);
    return Object.keys(newErrors).length === 0;
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();

    if (!validate()) {
      return;
    }

    const validItems = items
      .filter((item) => item.description.trim())
      .map(({ _rowId, _raw, ...item }) => item);

    onSubmit({
      unit_id: unitId,
      billing_period_start: billingPeriodStart || undefined,
      billing_period_end: billingPeriodEnd || undefined,
      due_date: dueDate,
      currency,
      notes: notes || undefined,
      items: validItems,
    });
  };

  const addItem = () => {
    setItems([...items, toFormItem({ description: '', quantity: 1, unit_price: 0 })]);
  };

  const removeItem = (index: number) => {
    if (items.length > 1) {
      setItems(items.filter((_, i) => i !== index));
    }
  };

  const updateItem = (index: number, field: keyof CreateInvoiceItem, value: string | number) => {
    const newItems = [...items];
    newItems[index] = { ...newItems[index], [field]: value };
    setItems(newItems);
  };

  /** Keep the typed text for the input and the parsed number for totals/submit. */
  const updateNumericItem = (index: number, field: NumericItemField, text: string) => {
    const newItems = [...items];
    const current = newItems[index];
    newItems[index] = {
      ...current,
      [field]: parseAmount(text),
      _raw: { ...current._raw, [field]: text },
    };
    setItems(newItems);
    setErrors((prev) => ({ ...prev, items: undefined }));
  };

  const calculateSubtotal = () => {
    return items.reduce((sum, item) => {
      const quantity = item.quantity ?? 0;
      const price = item.unit_price || 0;
      return sum + quantity * price;
    }, 0);
  };

  const calculateTax = () => {
    return items.reduce((sum, item) => {
      const quantity = item.quantity ?? 0;
      const price = item.unit_price || 0;
      const taxRate = item.tax_rate || 0;
      return sum + quantity * price * (taxRate / 100);
    }, 0);
  };

  return (
    <form onSubmit={handleSubmit} className="space-y-6">
      {/* Unit Selection */}
      <div>
        <label htmlFor="unit" className="block text-sm font-medium text-gray-700">
          {t('financial.form.unit')} *
        </label>
        <select
          id="unit"
          value={unitId}
          onChange={(e) => {
            setUnitId(e.target.value);
            setErrors({ ...errors, unit_id: undefined });
          }}
          className={`mt-1 block w-full px-3 py-2 border rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500 ${
            errors.unit_id ? 'border-red-300' : 'border-gray-300'
          }`}
        >
          <option value="">{t('financial.form.selectUnit')}</option>
          {units.map((unit) => (
            <option key={unit.id} value={unit.id}>
              {unit.building_name} - {unit.unit_number}
            </option>
          ))}
        </select>
        {errors.unit_id && <p className="mt-1 text-sm text-red-600">{errors.unit_id}</p>}
      </div>

      {/* Billing Period */}
      <div className="grid grid-cols-2 gap-4">
        <div>
          <label htmlFor="billing-period-start" className="block text-sm font-medium text-gray-700">
            {t('financial.invoiceForm.billingPeriodStart')}
          </label>
          <input
            type="date"
            id="billing-period-start"
            value={billingPeriodStart}
            onChange={(e) => setBillingPeriodStart(e.target.value)}
            className="mt-1 block w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
          />
        </div>
        <div>
          <label htmlFor="billing-period-end" className="block text-sm font-medium text-gray-700">
            {t('financial.invoiceForm.billingPeriodEnd')}
          </label>
          <input
            type="date"
            id="billing-period-end"
            value={billingPeriodEnd}
            onChange={(e) => setBillingPeriodEnd(e.target.value)}
            className="mt-1 block w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
          />
        </div>
      </div>

      {/* Due Date & Currency */}
      <div className="grid grid-cols-2 gap-4">
        <div>
          <label htmlFor="due-date" className="block text-sm font-medium text-gray-700">
            {t('financial.dueDate')} *
          </label>
          <input
            type="date"
            id="due-date"
            value={dueDate}
            onChange={(e) => {
              setDueDate(e.target.value);
              setErrors({ ...errors, due_date: undefined });
            }}
            className={`mt-1 block w-full px-3 py-2 border rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500 ${
              errors.due_date ? 'border-red-300' : 'border-gray-300'
            }`}
          />
          {errors.due_date && <p className="mt-1 text-sm text-red-600">{errors.due_date}</p>}
        </div>
        <div>
          <label htmlFor="currency" className="block text-sm font-medium text-gray-700">
            {t('financial.form.currency')}
          </label>
          <select
            id="currency"
            value={currency}
            onChange={(e) => setCurrency(e.target.value)}
            className="mt-1 block w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
          >
            <option value="EUR">EUR</option>
            <option value="USD">USD</option>
            <option value="GBP">GBP</option>
            <option value="CZK">CZK</option>
          </select>
        </div>
      </div>

      {/* Line Items */}
      <div>
        <div className="flex items-center justify-between mb-2">
          <span className="block text-sm font-medium text-gray-700">
            {t('financial.invoiceDetail.lineItems')} *
          </span>
          <button
            type="button"
            onClick={addItem}
            className="text-sm text-blue-600 hover:text-blue-800"
          >
            + {t('financial.invoiceForm.addItem')}
          </button>
        </div>
        {errors.items && <p className="mb-2 text-sm text-red-600">{errors.items}</p>}
        <div className="space-y-3">
          {items.map((item, index) => (
            <div key={item._rowId} className="grid grid-cols-12 gap-2 items-start">
              <div className="col-span-5">
                <input
                  type="text"
                  placeholder={t('financial.invoiceDetail.description')}
                  aria-label={t('financial.invoiceDetail.description')}
                  value={item.description}
                  onChange={(e) => updateItem(index, 'description', e.target.value)}
                  className="w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
                />
              </div>
              <div className="col-span-2">
                <input
                  type="number"
                  placeholder={t('financial.invoiceDetail.quantity')}
                  aria-label={t('financial.invoiceDetail.quantity')}
                  value={item._raw.quantity}
                  onChange={(e) => updateNumericItem(index, 'quantity', e.target.value)}
                  min="0"
                  step="0.01"
                  className="w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
                />
              </div>
              <div className="col-span-2">
                <input
                  type="number"
                  placeholder={t('financial.invoiceDetail.unitPrice')}
                  aria-label={t('financial.invoiceDetail.unitPrice')}
                  value={item._raw.unit_price}
                  onChange={(e) => updateNumericItem(index, 'unit_price', e.target.value)}
                  min="0"
                  step="0.01"
                  className="w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
                />
              </div>
              <div className="col-span-2">
                <input
                  type="number"
                  placeholder={t('financial.invoiceForm.taxRatePlaceholder')}
                  aria-label={t('financial.invoiceForm.taxRatePlaceholder')}
                  value={item._raw.tax_rate}
                  onChange={(e) => updateNumericItem(index, 'tax_rate', e.target.value)}
                  min="0"
                  max="100"
                  step="0.1"
                  className="w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
                />
              </div>
              <div className="col-span-1 flex items-center justify-center">
                <button
                  type="button"
                  onClick={() => removeItem(index)}
                  disabled={items.length === 1}
                  aria-label={t('financial.form.removeRow')}
                  title={t('financial.form.removeRow')}
                  className="text-red-600 hover:text-red-800 disabled:opacity-50 disabled:cursor-not-allowed"
                >
                  ✕
                </button>
              </div>
            </div>
          ))}
        </div>

        {/* Totals */}
        <div className="mt-4 border-t pt-4">
          <div className="flex justify-end space-x-8 text-sm">
            <div className="text-gray-500">
              {t('financial.totals.subtotal')}{' '}
              <span className="font-medium text-gray-900">
                {formatCurrency(calculateSubtotal(), currency)}
              </span>
            </div>
            <div className="text-gray-500">
              {t('financial.totals.tax')}{' '}
              <span className="font-medium text-gray-900">
                {formatCurrency(calculateTax(), currency)}
              </span>
            </div>
            <div className="text-gray-700 font-medium">
              {t('financial.totals.total')}{' '}
              <span className="text-gray-900">
                {formatCurrency(calculateSubtotal() + calculateTax(), currency)}
              </span>
            </div>
          </div>
        </div>
      </div>

      {/* Notes */}
      <div>
        <label htmlFor="notes" className="block text-sm font-medium text-gray-700">
          {t('financial.form.notes')}
        </label>
        <textarea
          id="notes"
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
          rows={3}
          className="mt-1 block w-full px-3 py-2 border border-gray-300 rounded-md shadow-sm focus:outline-none focus:ring-blue-500 focus:border-blue-500"
          placeholder={t('financial.invoiceForm.notesPlaceholder')}
        />
      </div>

      {/* Actions */}
      <div className="flex justify-end gap-3 pt-4 border-t">
        <button
          type="button"
          onClick={onCancel}
          disabled={isSubmitting}
          className="px-4 py-2 text-sm font-medium text-gray-700 bg-white border border-gray-300 rounded-md hover:bg-gray-50 disabled:opacity-50"
        >
          {t('common.cancel')}
        </button>
        <button
          type="submit"
          disabled={isSubmitting}
          className="px-4 py-2 text-sm font-medium text-white bg-blue-600 border border-transparent rounded-md hover:bg-blue-700 disabled:opacity-50"
        >
          {isSubmitting ? t('financial.invoiceForm.submitting') : t('financial.invoices.createNew')}
        </button>
      </div>
    </form>
  );
}

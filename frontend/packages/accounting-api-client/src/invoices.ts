/**
 * Invoice hooks for @ppt/accounting-api-client (UC-ACC-05).
 *
 * tanstack-query hooks over the accounting-server invoices REST surface
 * (CONTRACT §5e):
 *   GET /invoices, GET /invoices/{id}, GET /invoices/{id}/items,
 *   POST /invoices, PATCH /invoices/{id}, DELETE /invoices/{id},
 *   POST /invoices/{id}/issue, POST /invoices/{id}/duplicate.
 *
 * All calls carry the Bearer JWT (resource-server auth). Issuing an invoice
 * (UC-ACC-05) allocates a gapless number server-side, so on success we
 * invalidate both the detail and the list.
 */

'use client';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { request } from './client';
import { invoiceKeys } from './query-keys';
import type {
  CreateInvoice,
  Invoice,
  InvoiceItem,
  InvoiceStatus,
  InvoiceWithItems,
  UpdateInvoice,
} from './types';

/** Placeholder for the server-overwritten `CreateInvoice.tenant_id`. */
const NIL_UUID = '00000000-0000-0000-0000-000000000000';

/** List invoices (RLS scopes to the active company). UC-ACC-05 */
export function useInvoices(filters?: { status?: InvoiceStatus; contactId?: string }) {
  return useQuery({
    queryKey: invoiceKeys.list(filters),
    // `GET /invoices` takes no query parameters (the handler has no `Query`
    // extractor), so the filters are applied to the returned list instead of
    // being sent as params the server ignores.
    queryFn: async ({ signal }) => {
      const invoices = await request<Invoice[]>('/invoices', { signal });
      return invoices.filter(
        (inv) =>
          (!filters?.status || inv.status === filters.status) &&
          (!filters?.contactId || inv.contact_id === filters.contactId)
      );
    },
  });
}

/** Fetch a single invoice with its items. UC-ACC-05 */
export function useInvoice(id: string | undefined) {
  return useQuery({
    queryKey: invoiceKeys.detail(id ?? ''),
    queryFn: ({ signal }) => request<InvoiceWithItems>(`/invoices/${id}`, { signal }),
    enabled: !!id,
  });
}

/** Fetch only the line items of an invoice. UC-ACC-05 */
export function useInvoiceItems(id: string | undefined) {
  return useQuery({
    queryKey: invoiceKeys.items(id ?? ''),
    queryFn: ({ signal }) => request<InvoiceItem[]>(`/invoices/${id}/items`, { signal }),
    enabled: !!id,
  });
}

/** Create a draft invoice. UC-ACC-05 */
export function useCreateInvoice() {
  const qc = useQueryClient();
  return useMutation({
    // `tenant_id` and `number` are required by the server's `CreateInvoice`
    // struct even though it overwrites both; send placeholders when omitted so
    // the body deserializes.
    mutationFn: (body: CreateInvoice) =>
      request<Invoice>('/invoices', {
        method: 'POST',
        body: { ...body, tenant_id: body.tenant_id ?? NIL_UUID, number: body.number ?? '' },
      }),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: invoiceKeys.lists() });
    },
  });
}

/** Update a draft invoice. UC-ACC-05 */
export function useUpdateInvoice(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: UpdateInvoice) =>
      request<Invoice>(`/invoices/${id}`, { method: 'PATCH', body }),
    onSuccess: (updated) => {
      qc.invalidateQueries({ queryKey: invoiceKeys.lists() });
      // PATCH returns the base `Invoice` row; merge it so the cached detail
      // keeps its extension columns until the invalidation refetch lands.
      qc.setQueryData<InvoiceWithItems>(invoiceKeys.detail(id), (old) =>
        old ? { ...old, ...updated } : updated
      );
      qc.invalidateQueries({ queryKey: invoiceKeys.detail(id) });
    },
  });
}

/** Delete a draft invoice. UC-ACC-05 */
export function useDeleteInvoice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => request<void>(`/invoices/${id}`, { method: 'DELETE' }),
    onSuccess: (_data, id) => {
      qc.invalidateQueries({ queryKey: invoiceKeys.lists() });
      qc.removeQueries({ queryKey: invoiceKeys.detail(id) });
    },
  });
}

/**
 * Issue a draft invoice: allocates a gapless number and freezes the document
 * (UC-ACC-05 / UC-ACC-02.3). Returns the issued invoice with its number.
 */
export function useIssueInvoice() {
  const qc = useQueryClient();
  return useMutation({
    // The handler extracts `Json<IssueInvoiceRequest>`, so a JSON body is
    // mandatory even when no numbering series is chosen.
    mutationFn: (id: string) =>
      request<Invoice>(`/invoices/${id}/issue`, { method: 'POST', body: {} }),
    onSuccess: (issued, id) => {
      qc.invalidateQueries({ queryKey: invoiceKeys.lists() });
      qc.invalidateQueries({ queryKey: invoiceKeys.detail(id) });
      qc.setQueryData(invoiceKeys.detail(id), issued);
    },
  });
}

/** Duplicate an invoice into a new draft. UC-ACC-05 */
export function useDuplicateInvoice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => request<Invoice>(`/invoices/${id}/duplicate`, { method: 'POST' }),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: invoiceKeys.lists() });
    },
  });
}

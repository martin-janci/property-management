/// <reference types="vitest/globals" />
/**
 * Financial list routes — manager-role authorization gate.
 *
 * Code-review finding `code-review-ppt-web-core-financial-routes-unguarded`:
 * ppt-web gates every route individually via `<ProtectedRoute>` (there is no
 * global guard around `<AppRoutes />`). The sensitive financial *list* routes in
 * `financial.tsx` are wrapped `<ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>`
 * so a signed-in resident is shown Access-Denied and an anonymous visitor is
 * redirected to /login:
 *
 *   - /financial/invoices   (InvoiceManagementPageRoute)
 *   - /financial/reports    (FinancialReportsPageRoute)
 *   - /financial/budgets    (BudgetManagementPageRoute, list)
 *
 * The create / detail variants (`financial-detail.route.test.tsx`,
 * `financial-budgets.route.test.tsx`) and the accounting routes
 * (`accounting.role-gate.route.test.tsx`) already lock their role gate in, and
 * `core-route-groups-auth-guard.route.test.tsx` covers the auth-only `/financial`
 * + `/financial/payments` entries — but nothing asserted the manager gate on
 * these three list routes. This file is that regression coverage: drop the
 * `requiredRoles` from any of them and a resident would silently fetch org-wide
 * financial data; these tests fail if that gate regresses.
 *
 * The gate is exercised three ways per route: an authenticated resident is
 * denied (no data fetch, and NOT bounced to /login), an anonymous visitor is
 * redirected to /login, and a manager reaches the page (its list query fires).
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import { Suspense } from 'react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import type { AuthContextValue } from '../../contexts/AuthContext';
import { financialRoutes } from './financial';

const authState = vi.hoisted(() => ({ current: null as unknown as AuthContextValue }));

vi.mock('../../contexts/AuthContext', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../contexts/AuthContext')>();
  return { ...actual, useAuth: () => authState.current };
});

const mockShowToast = vi.fn();
vi.mock('../../components', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../components')>()),
  useToast: () => ({ showToast: mockShowToast }),
}));

// Network-free overrides for the list queries each manager wrapper fires once it
// mounts. Everything else stays the real export so query-key factories etc. work.
const api = vi.hoisted(() => ({
  listInvoices: vi.fn(),
  getIncomeStatement: vi.fn(),
  listBudgets: vi.fn(),
}));

vi.mock('@ppt/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@ppt/api-client')>()),
  ...api,
  useBuildings: () => ({
    data: { items: [{ id: 'bld-1', name: 'Tower A' }] },
    isLoading: false,
  }),
}));

function authed(role: string | null): AuthContextValue {
  return {
    login: vi.fn(),
    loginWithSsoCode: vi.fn(),
    logout: vi.fn(),
    refreshToken: vi.fn(),
    getAccessToken: () => null,
    setUser: vi.fn(),
    isAuthenticated: role !== null,
    isLoading: false,
    user:
      role === null
        ? null
        : ({
            id: 'user-1',
            email: 'x@example.com',
            role,
            organizationId: 'org-1',
          } as AuthContextValue['user']),
  } as AuthContextValue;
}

function renderAt(entry: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[entry]}>
        <Suspense fallback={<div>loading…</div>}>
          <Routes>
            <Route path="/login" element={<div data-testid="login-page" />} />
            {financialRoutes()}
          </Routes>
        </Suspense>
      </MemoryRouter>
    </QueryClientProvider>
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  // Keep every list query pending: the wrapper still *calls* its fetcher (which
  // is all the gate assertions need), while the page stays in its loading state
  // instead of rendering a data view against a synthetic payload. This keeps the
  // test about the authorization gate, not about each page's render shape.
  const pending = () => new Promise(() => {});
  api.listInvoices.mockImplementation(pending);
  api.getIncomeStatement.mockImplementation(pending);
  api.listBudgets.mockImplementation(pending);
});

/** Each sensitive list route and the query its wrapper fires once it mounts. */
const LIST_ROUTES: Array<{ path: string; fetched: () => ReturnType<typeof vi.fn> }> = [
  { path: '/financial/invoices', fetched: () => api.listInvoices },
  { path: '/financial/reports', fetched: () => api.getIncomeStatement },
  { path: '/financial/budgets', fetched: () => api.listBudgets },
];

describe('financial list routes — manager-role gate (resident denied)', () => {
  // A signed-in resident must NOT reach these pages: the wrapper never mounts, so
  // its data query never fires — and the deny must be an Access-Denied block, not
  // a redirect to /login (that would be the anonymous path).
  it.each(LIST_ROUTES)('denies a resident at $path', async ({ path, fetched }) => {
    authState.current = authed('resident');
    renderAt(path);
    await waitFor(() => expect(screen.queryByText('loading…')).toBeNull());
    expect(fetched()).not.toHaveBeenCalled();
    expect(screen.queryByTestId('login-page')).toBeNull();
  });
});

describe('financial list routes — manager-role gate (anonymous redirected)', () => {
  it.each(LIST_ROUTES)(
    'redirects an anonymous visitor from $path to /login',
    ({ path, fetched }) => {
      authState.current = authed(null);
      renderAt(path);
      expect(screen.getByTestId('login-page')).toBeInTheDocument();
      expect(fetched()).not.toHaveBeenCalled();
    }
  );
});

describe('financial list routes — manager-role gate (manager allowed)', () => {
  it.each(LIST_ROUTES)('lets a manager reach $path', async ({ path, fetched }) => {
    authState.current = authed('manager');
    renderAt(path);
    await waitFor(() => expect(fetched()).toHaveBeenCalled());
    expect(screen.queryByTestId('login-page')).toBeNull();
  });
});

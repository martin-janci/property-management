/**
 * TenantLifecyclePage — purge wizard + capability gating tests.
 *
 * NOTE: The main page's `PurgeWizard` is only rendered when the loaded tenant
 * has `softDeletedAt != null` — and the page currently hard-codes a tenant
 * fixture where that is `null`. Rather than mutate the page's internal state
 * from tests (brittle) or plumb a `defaultTenant` prop just for tests
 * (production code change), we render the exported `PurgeWizard` component
 * directly with a soft-deleted fixture for wizard-flow tests, and render the
 * full page for capability-gating tests.
 */

import { CapabilityProvider } from '@ppt/admin-ui';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { AdminAuthProvider } from '../auth/AdminAuthContext';
import { sessionTokenStore } from '../auth/tokenStore';
import { ToastProvider } from '../components/Toast';
import TenantLifecyclePage, { PurgeWizard, type TenantInfo } from './TenantLifecyclePage';

// ---------------------------------------------------------------------------
// i18next mock (TenantLifecyclePage + Toast use useTranslation)
//
// Returns the `defaultValue` (mirroring the real i18next fallback for a
// missing key) and interpolates any `{{var}}` placeholders from the options
// object, so these behavior tests keep asserting on the English copy rather
// than on translation keys. This mirrors the convention in
// LayoutManifestsPage.test.tsx.
// ---------------------------------------------------------------------------
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown> & { defaultValue?: string }) => {
      let out = opts?.defaultValue ?? key;
      if (opts) {
        for (const [k, v] of Object.entries(opts)) {
          if (k === 'defaultValue') continue;
          out = out.replace(new RegExp(`{{\\s*${k}\\s*}}`, 'g'), String(v));
        }
      }
      return out;
    },
    i18n: { changeLanguage: vi.fn() },
  }),
  initReactI18next: { type: '3rdParty', init: vi.fn() },
}));

// ---------------------------------------------------------------------------
// Fixtures + helpers
// ---------------------------------------------------------------------------

const DEMO_SLUG = 'dunajska-residences';

function makeQueryClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false, retryDelay: 0 } },
  });
}

interface RenderOptions {
  capabilities?: string[];
}

function Providers({
  capabilities = ['tenant_purge', 'tenant_export', 'tenant_restore'],
  children,
}: RenderOptions & { children: ReactNode }) {
  sessionStorage.clear();
  sessionTokenStore.set('test-token');
  const qc = makeQueryClient();
  return (
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AdminAuthProvider>
          <CapabilityProvider
            value={{ isPlatformPrincipal: true, capabilities: capabilities as never[] }}
          >
            <ToastProvider>{children}</ToastProvider>
          </CapabilityProvider>
        </AdminAuthProvider>
      </MemoryRouter>
    </QueryClientProvider>
  );
}

function renderPage(opts: RenderOptions = {}) {
  return render(
    <Providers {...opts}>
      <TenantLifecyclePage />
    </Providers>
  );
}

/** Soft-deleted, recently-exported tenant — opens the wizard at step 2. */
function softDeletedTenant(): TenantInfo {
  return {
    id: 'demo',
    slug: DEMO_SLUG,
    name: 'Dunajská Residences',
    softDeletedAt: new Date('2026-05-15T00:00:00Z'),
    // Recent export so step 1 auto-advances (exportAgeDays < 7).
    lastExportAt: new Date('2026-05-16T09:34:00Z'),
    lastExportBy: 'martin@rlt.sk',
    lastExportSizeGb: 2.3,
  };
}

function renderWizard(opts: RenderOptions = {}) {
  const onCancel = vi.fn();
  const result = render(
    <Providers {...opts}>
      <PurgeWizard tenant={softDeletedTenant()} onCancel={onCancel} />
    </Providers>
  );
  return { ...result, onCancel };
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe('TenantLifecyclePage — capability gating', () => {
  beforeEach(() => {
    vi.spyOn(globalThis, 'fetch');
    // Pin "now" to a date after the demo export so the wizard's step-1 check
    // is satisfied. Page tests don't open the wizard, but pinning is harmless.
    vi.spyOn(Date, 'now').mockReturnValue(new Date('2026-05-17T00:00:00Z').getTime());
  });

  afterEach(() => {
    sessionStorage.clear();
    vi.restoreAllMocks();
  });

  it('hides Start export button when tenant_export capability is absent', () => {
    vi.mocked(fetch).mockResolvedValue({ ok: false, status: 404 } as Response);
    renderPage({ capabilities: ['tenant_purge'] });
    expect(screen.queryByRole('button', { name: /start export/i })).toBeNull();
  });

  it('shows Start export button when tenant_export is present', () => {
    vi.mocked(fetch).mockResolvedValue({ ok: false, status: 404 } as Response);
    renderPage({ capabilities: ['tenant_export'] });
    expect(screen.getByRole('button', { name: /start export/i })).toBeDefined();
  });
});

describe('TenantLifecyclePage — restore upload', () => {
  beforeEach(() => {
    vi.spyOn(globalThis, 'fetch');
    vi.spyOn(Date, 'now').mockReturnValue(new Date('2026-05-17T00:00:00Z').getTime());
  });

  afterEach(() => {
    sessionStorage.clear();
    vi.restoreAllMocks();
  });

  /** Select a tarball in the restore card's hidden file input. */
  async function selectRestoreFile(
    user: ReturnType<typeof userEvent.setup>,
    container: HTMLElement
  ) {
    const file = new File(['tenant-dump'], 'dunajska.tar.gz', { type: 'application/gzip' });
    const input = container.querySelector<HTMLInputElement>('input[type="file"]');
    if (!input) throw new Error('restore file input not found');
    await user.upload(input, file);
    return file;
  }

  it('POSTs the selected tarball as multipart to the restore endpoint and shows success', async () => {
    const user = userEvent.setup();
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      const url = input.toString();
      if (url.endsWith('/api/v1/admin/tenants/restore') && init?.method === 'POST') {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            original_organization_id: '00000000-0000-0000-0000-000000000001',
            new_organization_id: '00000000-0000-0000-0000-0000000000ff',
            rows_restored: 1234,
            tables_restored: 42,
          }),
        } as Response;
      }
      return { ok: false, status: 404 } as Response;
    });

    const { container } = renderPage({ capabilities: ['tenant_restore'] });
    await selectRestoreFile(user, container);

    const uploadBtn = await screen.findByRole('button', { name: /^Upload$/i });
    await user.click(uploadBtn);

    // The restore endpoint was called with a multipart FormData body.
    await waitFor(() => {
      const call = vi
        .mocked(fetch)
        .mock.calls.find(([u]) => u.toString().endsWith('/api/v1/admin/tenants/restore'));
      expect(call).toBeDefined();
      const init = call?.[1];
      expect(init?.method).toBe('POST');
      expect(init?.body).toBeInstanceOf(FormData);
    });

    // Success toast references the newly-minted tenant id.
    await waitFor(() => expect(screen.getByText(/Tenant restored/i)).toBeDefined());
    await waitFor(() =>
      expect(screen.getByText(/00000000-0000-0000-0000-0000000000ff/)).toBeDefined()
    );
  });

  it('shows MFA-required toast on 401 from the restore endpoint', async () => {
    const user = userEvent.setup();
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      const url = input.toString();
      if (url.endsWith('/api/v1/admin/tenants/restore') && init?.method === 'POST') {
        return { ok: false, status: 401 } as Response;
      }
      return { ok: false, status: 404 } as Response;
    });

    const { container } = renderPage({ capabilities: ['tenant_restore'] });
    await selectRestoreFile(user, container);
    await user.click(await screen.findByRole('button', { name: /^Upload$/i }));

    await waitFor(() => expect(screen.getByText(/MFA required/i)).toBeDefined());
  });
});

describe('PurgeWizard — step 2 (slug confirmation)', () => {
  beforeEach(() => {
    vi.spyOn(globalThis, 'fetch');
    // 1 day after the demo export → step 1 auto-advances (exportAgeDays < 7).
    vi.spyOn(Date, 'now').mockReturnValue(new Date('2026-05-17T09:34:00Z').getTime());
  });

  afterEach(() => {
    sessionStorage.clear();
    vi.restoreAllMocks();
  });

  it('renders the slug confirmation input', async () => {
    renderWizard();
    const input = await screen.findByLabelText(`Type "${DEMO_SLUG}" to confirm`);
    expect(input).toBeDefined();
    expect((input as HTMLInputElement).tagName).toBe('INPUT');
  });

  it('"Continue to MFA" is disabled until typed text exactly matches the slug', async () => {
    const user = userEvent.setup();
    renderWizard();

    const input = (await screen.findByLabelText(
      `Type "${DEMO_SLUG}" to confirm`
    )) as HTMLInputElement;
    const continueBtn = screen.getByRole('button', {
      name: /Continue to MFA/i,
    }) as HTMLButtonElement;

    // Initially empty → disabled.
    expect(continueBtn.disabled).toBe(true);

    // Partial match → still disabled.
    await user.type(input, DEMO_SLUG.slice(0, -3));
    expect(continueBtn.disabled).toBe(true);

    // Finish typing → enabled.
    await user.type(input, DEMO_SLUG.slice(-3));
    expect(input.value).toBe(DEMO_SLUG);
    expect(continueBtn.disabled).toBe(false);
  });
});

describe('PurgeWizard — step 3 (audit reason + purge POST)', () => {
  beforeEach(() => {
    vi.spyOn(globalThis, 'fetch');
    vi.spyOn(Date, 'now').mockReturnValue(new Date('2026-05-17T09:34:00Z').getTime());
  });

  afterEach(() => {
    sessionStorage.clear();
    vi.restoreAllMocks();
  });

  /** Advance the wizard from step 2 → step 3 (slug already validated). */
  async function advanceToStep3(user: ReturnType<typeof userEvent.setup>) {
    const input = (await screen.findByLabelText(
      `Type "${DEMO_SLUG}" to confirm`
    )) as HTMLInputElement;
    await user.type(input, DEMO_SLUG);
    await user.click(screen.getByRole('button', { name: /Continue to MFA/i }));
  }

  it('renders AuditReasonPrompt when advanced to step 3', async () => {
    const user = userEvent.setup();
    renderWizard();
    await advanceToStep3(user);

    // AuditReasonPrompt's textarea has aria-label="Audit reason".
    await waitFor(() => expect(screen.getByLabelText('Audit reason')).toBeDefined());
  });

  it('shows MFA-required toast on 401 from purge endpoint', async () => {
    const user = userEvent.setup();
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      const url = input.toString();
      if (url.endsWith('/api/v1/admin/mfa/verify')) {
        return { ok: true, status: 200 } as Response;
      }
      if (url.includes('/purge') && init?.method === 'POST') {
        return { ok: false, status: 401 } as Response;
      }
      return { ok: false, status: 404 } as Response;
    });

    renderWizard();
    await advanceToStep3(user);

    // Fill audit reason (>=30 chars) and TOTP (6 digits).
    await user.type(
      screen.getByLabelText('Audit reason'),
      'Decommissioning per platform request 2026-05-17 ticket A1'
    );
    for (let i = 0; i < 6; i++) {
      await user.type(screen.getByLabelText(`Digit ${i + 1} of 6`), '1');
    }

    const purgeBtn = screen.getByRole('button', { name: /Verify and purge/i });
    await waitFor(() => expect((purgeBtn as HTMLButtonElement).disabled).toBe(false));
    await user.click(purgeBtn);

    await waitFor(() => expect(screen.getByText(/MFA required/i)).toBeDefined());
  });

  it('verifies the typed TOTP first and does not purge when it is rejected', async () => {
    const user = userEvent.setup();
    vi.mocked(fetch).mockImplementation(async (input) => {
      const url = input.toString();
      if (url.endsWith('/api/v1/admin/mfa/verify')) {
        return { ok: false, status: 401 } as Response;
      }
      return { ok: true, status: 200, json: async () => ({}) } as Response;
    });

    renderWizard();
    await advanceToStep3(user);

    await user.type(
      screen.getByLabelText('Audit reason'),
      'Decommissioning per platform request 2026-05-17 ticket A1'
    );
    for (let i = 0; i < 6; i++) {
      await user.type(screen.getByLabelText(`Digit ${i + 1} of 6`), '1');
    }

    const purgeBtn = screen.getByRole('button', { name: /Verify and purge/i });
    await waitFor(() => expect((purgeBtn as HTMLButtonElement).disabled).toBe(false));
    await user.click(purgeBtn);

    await waitFor(() => expect(screen.getByText(/MFA required/i)).toBeDefined());
    const calls = vi.mocked(fetch).mock.calls.map(([u]) => u.toString());
    const verifyCall = vi
      .mocked(fetch)
      .mock.calls.find(([u]) => u.toString().endsWith('/api/v1/admin/mfa/verify'));
    expect(JSON.parse(String(verifyCall?.[1]?.body))).toEqual({ code: '111111' });
    expect(calls.some((u) => u.includes('/purge'))).toBe(false);
  });

  it('shows Network error toast when purge fetch throws', async () => {
    const user = userEvent.setup();
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      const url = input.toString();
      if (url.endsWith('/api/v1/admin/mfa/verify')) {
        return { ok: true, status: 200 } as Response;
      }
      if (url.includes('/purge') && init?.method === 'POST') {
        throw new TypeError('Network error');
      }
      return { ok: false, status: 404 } as Response;
    });

    renderWizard();
    await advanceToStep3(user);

    await user.type(
      screen.getByLabelText('Audit reason'),
      'Decommissioning per platform request 2026-05-17 ticket A1'
    );
    for (let i = 0; i < 6; i++) {
      await user.type(screen.getByLabelText(`Digit ${i + 1} of 6`), '1');
    }

    const purgeBtn = screen.getByRole('button', { name: /Verify and purge/i });
    await waitFor(() => expect((purgeBtn as HTMLButtonElement).disabled).toBe(false));
    await user.click(purgeBtn);

    await waitFor(() => expect(screen.getByText(/Network error/i)).toBeDefined());
  });
});

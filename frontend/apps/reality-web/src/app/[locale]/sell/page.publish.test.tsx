/**
 * Regression test for the sell-wizard persistence gap
 * (code-review-reality-web-sell-wizard-no-persist).
 *
 * Before the fix, the Publish button flipped `submitted` to the success
 * screen WITHOUT ever calling the API — every seller submission was silently
 * discarded. These tests assert the Publish handler now POSTs via
 * `createListing`, only shows the success screen on a resolved 2xx, surfaces a
 * form-level error banner on failure (keeping the wizard open), and disables
 * the button while the request is in flight.
 *
 * Follow-up (#3016): step 5 used to collect contactName/contactPhone/
 * contactEmail that `handlePublish` then dropped (they were never in the
 * `ListingDraft` POST body). Those inputs were removed — contact comes from
 * the authenticated realtor profile. The `does not render seller contact
 * inputs` test below pins that removal (it fails on `main`, where the inputs
 * exist).
 */

import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createListing, RealtorApiError } from '@/lib/realtor-api';
import SellPage from './page';

// Keep the real RealtorApiError (handlePublish uses `instanceof`); stub only
// the network call.
vi.mock('@/lib/realtor-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/realtor-api')>();
  return { ...actual, createListing: vi.fn(), updateListing: vi.fn() };
});

// The wizard reads the auth state to warn anonymous visitors up front; the
// submit flow under test runs as a signed-in user.
vi.mock('@/lib/auth-context', () => ({
  useAuth: () => ({ isAuthenticated: true, isLoading: false }),
}));

// Override the global next-intl mock (src/test/setup.tsx) to add `t.rich`,
// which the step-5 terms label uses — the setup mock's `t` has no `.rich`.
vi.mock('next-intl', () => {
  const t = Object.assign((key: string) => key, { rich: (key: string) => key });
  return {
    useTranslations: () => t,
    useLocale: () => 'en',
    useMessages: () => ({}),
    NextIntlClientProvider: ({ children }: { children: React.ReactNode }) => children,
  };
});

// Header/Footer pull in the auth context (useAuth → AuthProvider), which is
// irrelevant to the wizard submit flow under test — stub them out.
vi.mock('@/components/ui', () => ({
  Header: () => null,
  Footer: () => null,
}));

const mockCreateListing = vi.mocked(createListing);

/** Drive the wizard through all 5 steps with valid data, stopping on step 5. */
function fillWizardToPublish() {
  // Step 1 — type + location (defaults: sale / apartment)
  fireEvent.change(screen.getByLabelText('fields.address'), { target: { value: 'Hlavna 1' } });
  fireEvent.change(screen.getByLabelText('fields.city'), { target: { value: 'Bratislava' } });
  // postalCode is a required server field (#3052): the wizard must collect it
  // and send it, otherwise the Publish POST 422s on the missing field.
  fireEvent.change(screen.getByLabelText('fields.postalCode'), { target: { value: '81101' } });
  fireEvent.click(screen.getByRole('button', { name: 'next' }));

  // Step 2 — details
  fireEvent.change(screen.getByLabelText('fields.area'), { target: { value: '65' } });
  fireEvent.change(screen.getByLabelText('fields.rooms'), { target: { value: '3' } });
  fireEvent.click(screen.getByRole('button', { name: 'next' }));

  // Step 3 — photos (no required fields)
  fireEvent.click(screen.getByRole('button', { name: 'next' }));

  // Step 4 — price
  fireEvent.change(screen.getByLabelText('fields.price'), { target: { value: '120000' } });
  fireEvent.click(screen.getByRole('button', { name: 'next' }));

  // Step 5 — summary + terms. Seller contact (name/phone/email) is no longer
  // collected here: the listing is associated with the authenticated realtor
  // server-side, so those inputs were removed (#3016). Just accept the terms.
  fireEvent.click(screen.getByRole('checkbox'));
}

describe('SellPage — Publish persists the listing', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('POSTs the mapped payload via createListing exactly once', async () => {
    mockCreateListing.mockResolvedValue({ id: 'lst_1' } as never);
    render(<SellPage />);
    fillWizardToPublish();

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    await waitFor(() => expect(mockCreateListing).toHaveBeenCalledTimes(1));
    expect(mockCreateListing).toHaveBeenCalledWith(
      expect.objectContaining({
        transactionType: 'sale',
        propertyType: 'apartment',
        street: 'Hlavna 1',
        city: 'Bratislava',
        // #3052: the wizard's `area` input must map to the server's `sizeSqm`
        // field, and `postalCode` (a required server field) must be collected
        // and sent — otherwise the Publish POST 422s.
        sizeSqm: 65,
        postalCode: '81101',
        rooms: 3,
        price: 120000,
        currency: 'EUR',
        isNegotiable: false,
      })
    );
    const payload = mockCreateListing.mock.calls[0][0];
    // #3052: the payload must NOT carry the client-only `area` key the server
    // doesn't understand — it is mapped to `sizeSqm`.
    expect(payload).not.toHaveProperty('area');
    expect(payload).toHaveProperty('sizeSqm', 65);
    expect(payload).toHaveProperty('postalCode', '81101');
    // Regression (#3016): the dropped contact fields must not silently
    // reappear in the POST body — the payload carries no contact keys.
    expect(payload).not.toHaveProperty('contactName');
    expect(payload).not.toHaveProperty('contactPhone');
    expect(payload).not.toHaveProperty('contactEmail');
  });

  it('does not render seller contact inputs on step 5 (#3016)', () => {
    mockCreateListing.mockResolvedValue({ id: 'lst_1' } as never);
    render(<SellPage />);
    fillWizardToPublish();

    // We are on step 5 (the terms checkbox and Publish button are present)…
    expect(screen.getByRole('button', { name: 'publish' })).toBeInTheDocument();
    // …but the contact inputs the wizard used to ask for (and drop) are gone.
    expect(screen.queryByLabelText('fields.contactName')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('fields.contactPhone')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('fields.contactEmail')).not.toBeInTheDocument();
  });

  it('shows the success screen only after a resolved 2xx', async () => {
    mockCreateListing.mockResolvedValue({ id: 'lst_1' } as never);
    render(<SellPage />);
    fillWizardToPublish();

    // Success screen is not shown before the request resolves.
    expect(screen.queryByText('submittedTitle')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    expect(await screen.findByText('submittedTitle')).toBeInTheDocument();
  });

  it('renders an error banner and stays on the wizard when the POST fails', async () => {
    mockCreateListing.mockRejectedValue(new RealtorApiError('nope', 500));
    render(<SellPage />);
    fillWizardToPublish();

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    const alert = await screen.findByRole('alert');
    // Translated off the error code (`realtor.errorRequestFailed`), never the
    // developer-facing English `message`.
    expect(alert).toHaveTextContent('errorRequestFailed');
    expect(alert).not.toHaveTextContent('nope');
    // Wizard remains — the success screen was NOT shown.
    expect(screen.queryByText('submittedTitle')).not.toBeInTheDocument();
  });

  it('disables the Publish button while the request is in flight', async () => {
    let resolve: (v: unknown) => void = () => {};
    mockCreateListing.mockReturnValue(
      new Promise((r) => {
        resolve = r;
      }) as never
    );
    render(<SellPage />);
    fillWizardToPublish();

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    await waitFor(() => {
      const btn = screen.getByRole('button', { name: 'publishing' });
      expect(btn).toBeDisabled();
    });

    resolve({ id: 'lst_1' }); // let the pending request settle for cleanup
  });
  it('sends trimmed street/city when the user typed surrounding spaces', async () => {
    mockCreateListing.mockResolvedValue({ id: 'lst_1' } as never);
    render(<SellPage />);
    fireEvent.change(screen.getByLabelText('fields.address'), {
      target: { value: '  Hlavna 1  ' },
    });
    fireEvent.change(screen.getByLabelText('fields.city'), { target: { value: ' Bratislava ' } });
    fireEvent.change(screen.getByLabelText('fields.postalCode'), { target: { value: '81101' } });
    fireEvent.click(screen.getByRole('button', { name: 'next' }));
    fireEvent.change(screen.getByLabelText('fields.area'), { target: { value: '65' } });
    fireEvent.change(screen.getByLabelText('fields.rooms'), { target: { value: '3' } });
    fireEvent.click(screen.getByRole('button', { name: 'next' }));
    fireEvent.click(screen.getByRole('button', { name: 'next' }));
    fireEvent.change(screen.getByLabelText('fields.price'), { target: { value: '120000' } });
    fireEvent.click(screen.getByRole('button', { name: 'next' }));
    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    await waitFor(() => expect(mockCreateListing).toHaveBeenCalledTimes(1));
    const payload = mockCreateListing.mock.calls[0][0];
    expect(payload.street).toBe('Hlavna 1');
    expect(payload.city).toBe('Bratislava');
    expect(payload.title).toBe('apartment Bratislava');
  });

  it('shows the generic submitFailed message for a non-RealtorApiError', async () => {
    mockCreateListing.mockRejectedValue(new TypeError('network down'));
    render(<SellPage />);
    fillWizardToPublish();
    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('submitFailed');
    expect(alert).not.toHaveTextContent('network down');
  });

  it('keeps Publish disabled until the terms are accepted and never POSTs', () => {
    render(<SellPage />);
    fillWizardToPublish();
    const publish = screen.getByRole('button', { name: 'publish' });
    expect(publish).toBeEnabled();
    fireEvent.click(screen.getByRole('checkbox')); // untick
    expect(publish).toBeDisabled();
    fireEvent.click(publish);
    expect(mockCreateListing).not.toHaveBeenCalled();
  });

  it('allows retry after a failed POST and clears the error on success', async () => {
    mockCreateListing
      .mockRejectedValueOnce(new RealtorApiError('boom', 500))
      .mockResolvedValueOnce({ id: 'lst_1' } as never);
    render(<SellPage />);
    fillWizardToPublish();

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('errorRequestFailed');

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));
    expect(await screen.findByText('submittedTitle')).toBeInTheDocument();
    expect(mockCreateListing).toHaveBeenCalledTimes(2);
  });

  it('asks the visitor to sign in when the POST answers 401', async () => {
    mockCreateListing.mockRejectedValue(new RealtorApiError('Request failed (401)', 401));
    render(<SellPage />);
    fillWizardToPublish();

    fireEvent.click(screen.getByRole('button', { name: 'publish' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('signInRequired');
    expect(alert).not.toHaveTextContent('401');
  });
});

/// <reference types="vitest/globals" />
/**
 * RegistryPage review-action regression tests (IG3).
 *
 * Finding (code-review, completeness): the registry review UI in ppt-web only
 * offered Approve. `handlePetReview` / `handleVehicleReview` ran a plain
 * confirm() dialog and then called the review mutation hard-coded to
 * `{ approve: true }` — there was no reject (decline) path at all, even though
 * the API (`ReviewRegistrationRequest { approve: boolean; rejectionReason? }`)
 * and the `ReviewRegistrationModal` component both fully support reject.
 *
 * These tests lock in the modal-based flow: `onReview` opens the approve/reject
 * modal, and BOTH outcomes reach the mutation — approve as `{ approve: true }`
 * and reject as `{ approve: false, rejectionReason }`.
 *
 * They fail on the pre-fix page (which never renders the modal, so the
 * `modal-reject` / `modal-approve` buttons don't exist) and pass once the page
 * wires the modal's onApprove/onReject handlers to the review mutation.
 */
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

const mutations = vi.hoisted(() => ({
  reviewPet: vi.fn<[unknown], Promise<unknown>>(() => Promise.resolve({})),
  reviewVehicle: vi.fn<[unknown], Promise<unknown>>(() => Promise.resolve({})),
}));

vi.mock('../hooks/useRegistry', () => ({
  useRegistryApi: () => ({
    usePetsList: () => ({ data: undefined, isLoading: false, error: null }),
    useVehiclesList: () => ({ data: undefined, isLoading: false, error: null }),
    useDeletePet: () => ({ mutateAsync: vi.fn(), isPending: false }),
    useReviewPet: () => ({ mutateAsync: mutations.reviewPet, isPending: false }),
    useDeleteVehicle: () => ({ mutateAsync: vi.fn(), isPending: false }),
    useReviewVehicle: () => ({ mutateAsync: mutations.reviewVehicle, isPending: false }),
  }),
}));

vi.mock('../../../components', () => ({
  useToastOptional: () => ({ showToast: vi.fn(), removeToast: vi.fn() }),
}));

vi.mock('react-router-dom', async (importActual) => {
  const actual = await importActual<typeof import('react-router-dom')>();
  return { ...actual, useNavigate: () => vi.fn() };
});

// Confirm dialog must NOT be how review is reached anymore. Resolve false so
// that if the page ever fell back to the old confirm()-then-approve flow the
// review mutation would never fire and these assertions would fail loudly.
vi.mock('../../../components/useConfirmDialog', () => ({
  useConfirmDialog: () => ({
    confirm: () => Promise.resolve(false),
    confirmDialog: null,
  }),
}));

vi.mock('../components/PetRegistrationList', () => ({
  PetRegistrationList: ({ onReview }: { onReview: (id: string) => void }) => (
    <button type="button" onClick={() => onReview('pet-1')}>
      review-pet
    </button>
  ),
}));

vi.mock('../components/VehicleRegistrationList', () => ({
  VehicleRegistrationList: ({ onReview }: { onReview: (id: string) => void }) => (
    <button type="button" onClick={() => onReview('vehicle-1')}>
      review-vehicle
    </button>
  ),
}));

// Stand-in modal exposing both outcomes. The reject button supplies a reason,
// exactly as the real ReviewRegistrationModal does.
vi.mock('../components/ReviewRegistrationModal', () => ({
  ReviewRegistrationModal: ({
    isOpen,
    onApprove,
    onReject,
  }: {
    isOpen: boolean;
    onApprove: () => void;
    onReject: (reason: string) => void;
  }) =>
    isOpen ? (
      <div>
        <button type="button" onClick={onApprove}>
          modal-approve
        </button>
        <button type="button" onClick={() => onReject('too many pets in unit')}>
          modal-reject
        </button>
      </div>
    ) : null,
}));

import { RegistryPage } from './RegistryPage';

function switchToVehiclesTab() {
  fireEvent.click(screen.getByRole('button', { name: /vehicles/i }));
}

afterEach(() => {
  vi.clearAllMocks();
  mutations.reviewPet.mockResolvedValue({});
  mutations.reviewVehicle.mockResolvedValue({});
});

describe('RegistryPage review actions (approve + reject)', () => {
  it('opening the pet review modal does not auto-approve', () => {
    render(<RegistryPage />);
    fireEvent.click(screen.getByText('review-pet'));
    // The modal is open (decision is the manager's) — no mutation yet.
    expect(screen.getByText('modal-reject')).toBeTruthy();
    expect(mutations.reviewPet).not.toHaveBeenCalled();
  });

  it('rejects a pet registration with a reason via the modal', async () => {
    render(<RegistryPage />);
    fireEvent.click(screen.getByText('review-pet'));
    fireEvent.click(screen.getByText('modal-reject'));

    await waitFor(() => expect(mutations.reviewPet).toHaveBeenCalled());
    expect(mutations.reviewPet).toHaveBeenCalledWith({
      id: 'pet-1',
      data: { approve: false, rejectionReason: 'too many pets in unit' },
    });
  });

  it('approves a pet registration via the modal', async () => {
    render(<RegistryPage />);
    fireEvent.click(screen.getByText('review-pet'));
    fireEvent.click(screen.getByText('modal-approve'));

    await waitFor(() => expect(mutations.reviewPet).toHaveBeenCalled());
    expect(mutations.reviewPet).toHaveBeenCalledWith({
      id: 'pet-1',
      data: { approve: true },
    });
  });

  it('rejects a vehicle registration with a reason via the modal', async () => {
    render(<RegistryPage />);
    switchToVehiclesTab();
    fireEvent.click(screen.getByText('review-vehicle'));
    fireEvent.click(screen.getByText('modal-reject'));

    await waitFor(() => expect(mutations.reviewVehicle).toHaveBeenCalled());
    expect(mutations.reviewVehicle).toHaveBeenCalledWith({
      id: 'vehicle-1',
      data: { approve: false, rejectionReason: 'too many pets in unit' },
    });
  });
});

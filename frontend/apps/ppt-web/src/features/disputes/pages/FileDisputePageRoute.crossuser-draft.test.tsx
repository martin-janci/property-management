/// <reference types="vitest/globals" />
/**
 * Cross-user dispute-draft isolation regression (security).
 *
 * The dispute-filing form auto-saves an in-progress draft to localStorage
 * (`useDraftStorage`, Epic 80 AC-4). Before the fix the draft lived under a
 * single GLOBAL key (`ppt-dispute-filing-draft`), not namespaced per user, and
 * was only ever dropped by an explicit `logout()` purge
 * (`purgeAuthedLocalStorage`). A session can end WITHOUT an explicit logout —
 * a silent-refresh failure (`refreshTokenInternal`'s catch) or the cold-boot
 * stale-token purge both clear the session but do NOT run that purge — so the
 * draft survived, and the next user to open "File a dispute" on the same
 * workstation had the previous user's confidential draft restored into their
 * own form.
 *
 * This drives that exact shared-workstation sequence through the real route +
 * form: the fix namespaces the draft key per user id, so the restore can no
 * longer cross a user boundary even when no purge runs.
 */
import { act, fireEvent, render, screen } from '@testing-library/react';
import { FileDisputePageRoute } from './FileDisputePageRoute';

type TestUser = { id: string; organizationId: string };

// Controllable authenticated user, swapped between the two renders.
let currentUser: TestUser | null = null;
vi.mock('../../../contexts', () => ({
  useAuth: () => ({ user: currentUser }),
}));

// api-client: no units (simplest valid form), inert create hook.
vi.mock('@ppt/api-client', () => ({
  useCreateDispute: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useMyUnits: () => ({ data: [], isLoading: false }),
}));

vi.mock('../../../components', () => ({
  useToast: () => ({ showToast: vi.fn() }),
  AuthRequiredGate: () => <div>auth required</div>,
}));
vi.mock('../../../components/Spinner', () => ({ Spinner: () => <div>loading</div> }));

const mockNavigate = vi.fn();
vi.mock('react-router-dom', async (importOriginal) => {
  const actual = await importOriginal<typeof import('react-router-dom')>();
  return { ...actual, useNavigate: () => mockNavigate };
});

const ALICE: TestUser = { id: 'user-alice', organizationId: 'org-1' };
const BOB: TestUser = { id: 'user-bob', organizationId: 'org-1' };

describe('FileDisputePageRoute · cross-user draft isolation', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.runOnlyPendingTimers();
    vi.useRealTimers();
  });

  it("does not restore Alice's auto-saved draft into Bob's form after a non-logout session change", () => {
    const SECRET = "Alice's confidential dispute about a neighbour";

    // ── Alice fills the form; the draft auto-saves after the debounce. ──
    currentUser = ALICE;
    const alice = render(<FileDisputePageRoute />);
    fireEvent.change(screen.getByLabelText(/^subject/i), { target: { value: SECRET } });
    act(() => {
      vi.advanceTimersByTime(800);
    });

    // ── Alice's session ends WITHOUT an explicit logout (no purge runs) — e.g.
    //    a silent-refresh failure bounced her to the login screen — and the SPA
    //    unmounts her route. ──
    alice.unmount();

    // ── Bob logs in on the same workstation and opens the filing form. ──
    currentUser = BOB;
    render(<FileDisputePageRoute />);

    // Bob must see a blank form — never Alice's confidential draft.
    const bobSubject = screen.getByLabelText(/^subject/i) as HTMLInputElement;
    expect(bobSubject.value).toBe('');
    expect(screen.queryByText(/restored your saved draft/i)).not.toBeInTheDocument();
  });

  it("keeps each user's draft isolated so Alice still recovers her own", () => {
    // Alice drafts, leaves (no logout), comes back later: her own draft is
    // still restorable — namespacing isolates users without losing self-recovery.
    const ALICE_DRAFT = 'Noise complaint Alice is still writing';

    currentUser = ALICE;
    const first = render(<FileDisputePageRoute />);
    fireEvent.change(screen.getByLabelText(/^subject/i), { target: { value: ALICE_DRAFT } });
    act(() => {
      vi.advanceTimersByTime(800);
    });
    first.unmount();

    // Bob in between — his blank session must not clobber Alice's stored draft.
    currentUser = BOB;
    const bob = render(<FileDisputePageRoute />);
    bob.unmount();

    // Alice returns.
    currentUser = ALICE;
    render(<FileDisputePageRoute />);
    expect((screen.getByLabelText(/^subject/i) as HTMLInputElement).value).toBe(ALICE_DRAFT);
  });
});

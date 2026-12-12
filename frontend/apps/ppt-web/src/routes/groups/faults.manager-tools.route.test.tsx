/// <reference types="vitest/globals" />
/**
 * Fault detail — manager tools (Story 4.3 / 4.4).
 *
 * `useAssignFault`, `useAddWorkNote` and `useFaultComments` existed in
 * `@ppt/api-client` but no screen used them. The detail route now gives
 * managers an assignment picker (org members with a manager-level role), a
 * work-note form and the comments / work-notes list; residents see none of it.
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { Suspense } from 'react';
import { MemoryRouter, Routes } from 'react-router-dom';
import type { AuthContextValue } from '../../contexts/AuthContext';

const authState = vi.hoisted(() => ({ role: 'manager' as string }));
const toastState = vi.hoisted(() => ({ showToast: vi.fn() }));
const hooks = vi.hoisted(() => ({
  assign: vi.fn(),
  addWorkNote: vi.fn(),
  useFaultComments: vi.fn(),
  useOrgMembers: vi.fn(),
  idle: () => ({ mutate: vi.fn(), isPending: false }),
}));

function auth(): AuthContextValue {
  return {
    isAuthenticated: true,
    isLoading: false,
    user: {
      id: 'user-1',
      email: 'u@x.z',
      role: authState.role,
      organizationId: 'org-1',
    } as AuthContextValue['user'],
    login: vi.fn(),
    loginWithSsoCode: vi.fn(),
    logout: vi.fn(),
    refreshToken: vi.fn(),
    getAccessToken: () => null,
    setUser: vi.fn(),
  };
}

vi.mock('../../contexts/AuthContext', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../contexts/AuthContext')>()),
  useAuth: () => auth(),
}));
vi.mock('../../contexts', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../contexts')>()),
  useAuth: () => auth(),
}));
vi.mock('../../components', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../components')>()),
  useToast: () => ({ showToast: toastState.showToast }),
}));

vi.mock('@ppt/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@ppt/api-client')>()),
  getToken: () => 'test-token',
  useFault: () => ({
    data: {
      fault: {
        id: 'f-1',
        organization_id: 'org-1',
        building_id: 'b-1',
        unit_id: null,
        reporter_id: 'rep-1',
        title: 'Dripping tap in unit 3B',
        description: 'Water everywhere',
        location_description: null,
        category: 'plumbing',
        priority: 'medium',
        status: 'triaged',
        assigned_to: null,
        created_at: '2026-06-01T00:00:00Z',
        updated_at: '2026-06-01T00:00:00Z',
        reporter_name: 'Rita Reporter',
        reporter_email: 'rita@x.z',
        building_name: 'Maple Court',
        building_address: '1 Maple St',
        attachment_count: 0,
        comment_count: 2,
      },
      timeline: [],
      attachments: [],
    },
    isLoading: false,
    error: null,
  }),
  useFaultComments: (id: string) => hooks.useFaultComments(id),
  useOrgMembers: (orgId: string | undefined) => hooks.useOrgMembers(orgId),
  useAssignFault: () => ({ mutate: hooks.assign, isPending: false }),
  useAddWorkNote: () => ({ mutate: hooks.addWorkNote, isPending: false }),
  useTriageFault: hooks.idle,
  useResolveFault: hooks.idle,
  useConfirmFault: hooks.idle,
  useReopenFault: hooks.idle,
  useAddComment: hooks.idle,
  useAddAttachment: hooks.idle,
  useDeleteAttachment: hooks.idle,
  useWithdrawFault: hooks.idle,
  useBuildings: () => ({ data: undefined }),
}));

import { faultAssigneeOptions, faultRoutes, mapApiFaultCommentToUi } from './faults';

const MEMBERS = [
  {
    user_id: 'u-tom',
    name: 'Tom Tech',
    email: 't@x.z',
    role_name: 'TM',
    role_type: 'technical_manager',
  },
  {
    user_id: 'u-res',
    name: 'Rita Resident',
    email: 'r@x.z',
    role_name: 'R',
    role_type: 'resident',
  },
  { user_id: 'u-ann', name: 'Ann Manager', email: 'a@x.z', role_name: 'M', role_type: 'manager' },
];

const COMMENTS = [
  {
    id: 'c-1',
    fault_id: 'f-1',
    author_id: 'rep-1',
    author_name: 'Rita Reporter',
    content: 'Still dripping',
    is_internal: false,
    kind: 'comment' as const,
    created_at: '2026-06-02T00:00:00Z',
  },
  {
    id: 'w-1',
    fault_id: 'f-1',
    author_id: 'u-tom',
    author_name: 'Tom Tech',
    content: 'Ordered a new washer',
    is_internal: true,
    kind: 'work_note' as const,
    created_at: '2026-06-03T00:00:00Z',
  },
];

function renderDetail() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={['/faults/f-1']}>
        <Suspense fallback={<div>loading…</div>}>
          <Routes>{faultRoutes()}</Routes>
        </Suspense>
      </MemoryRouter>
    </QueryClientProvider>
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  authState.role = 'manager';
  hooks.useFaultComments.mockReturnValue({
    data: COMMENTS,
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  });
  hooks.useOrgMembers.mockReturnValue({ data: { members: MEMBERS, total: 3 } });
});

describe('fault detail manager tools', () => {
  it('offers only manager-level staff, sorted, and assigns the picked one', async () => {
    const user = userEvent.setup();
    renderDetail();

    const select = await screen.findByLabelText('Assignee');
    const options = Array.from((select as HTMLSelectElement).options).map((o) => o.text);
    expect(options).toEqual(['Select a staff member', 'Ann Manager', 'Tom Tech']);
    expect(hooks.useOrgMembers).toHaveBeenCalledWith('org-1');

    const assignBtn = screen.getByRole('button', { name: 'Assign' });
    expect(assignBtn).toBeDisabled();
    await user.selectOptions(select, 'u-tom');
    await user.click(assignBtn);
    expect(hooks.assign).toHaveBeenCalledWith('u-tom', expect.any(Object));
  });

  it('lists comments and work notes with their badges', async () => {
    renderDetail();
    expect(await screen.findByText('Comments & work notes')).toBeInTheDocument();
    expect(hooks.useFaultComments).toHaveBeenCalledWith('f-1');
    expect(screen.getByText('Still dripping')).toBeInTheDocument();
    expect(screen.getByText('Ordered a new washer')).toBeInTheDocument();
    expect(screen.getByText('Work note')).toBeInTheDocument();
    expect(screen.getByText('Internal')).toBeInTheDocument();
  });

  it('adds a work note and toasts on success', async () => {
    hooks.addWorkNote.mockImplementation((_vars, opts?: { onSuccess?: () => void }) =>
      opts?.onSuccess?.()
    );
    const user = userEvent.setup();
    renderDetail();

    const textarea = await screen.findByRole('textbox', { name: 'Add work note' });
    await user.type(textarea, 'Replaced the washer');
    await user.click(screen.getByRole('button', { name: 'Add work note' }));

    expect(hooks.addWorkNote).toHaveBeenCalledWith(
      { content: 'Replaced the washer' },
      expect.any(Object)
    );
    await waitFor(() =>
      expect(toastState.showToast).toHaveBeenCalledWith(
        expect.objectContaining({ type: 'success', title: 'Work note added' })
      )
    );
  });

  it('shows none of the manager tools to a resident', async () => {
    authState.role = 'resident';
    renderDetail();

    expect(await screen.findByText('Dripping tap in unit 3B')).toBeInTheDocument();
    expect(screen.queryByLabelText('Assignee')).toBeNull();
    expect(screen.queryByText('Comments & work notes')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Add work note' })).toBeNull();
    // Manager-only data is not requested for residents.
    expect(hooks.useFaultComments).toHaveBeenCalledWith('');
    expect(hooks.useOrgMembers).toHaveBeenCalledWith(undefined);
  });
});

describe('fault manager mappers', () => {
  it('faultAssigneeOptions keeps manager-level roles and falls back to email', () => {
    expect(
      faultAssigneeOptions([
        ...MEMBERS,
        { user_id: 'u-x', name: '', email: 'x@x.z', role_type: 'org_admin' },
      ])
    ).toEqual([
      { id: 'u-ann', name: 'Ann Manager' },
      { id: 'u-tom', name: 'Tom Tech' },
      { id: 'u-x', name: 'x@x.z' },
    ]);
  });

  it('mapApiFaultCommentToUi defaults the kind to comment', () => {
    const { kind: _kind, ...legacy } = COMMENTS[0];
    expect(mapApiFaultCommentToUi(legacy).kind).toBe('comment');
    expect(mapApiFaultCommentToUi(COMMENTS[1])).toEqual({
      id: 'w-1',
      authorName: 'Tom Tech',
      content: 'Ordered a new washer',
      isInternal: true,
      kind: 'work_note',
      createdAt: '2026-06-03T00:00:00Z',
    });
  });
});

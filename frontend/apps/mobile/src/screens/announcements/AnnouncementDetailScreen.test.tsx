/**
 * AnnouncementDetailScreen — render + acknowledge coverage
 * (closes code-review-mobile-rn-announcement-detail-no-tests).
 *
 * The detail screen (Story 6.2 read-receipt & acknowledgment flow) shipped with
 * no test coverage. This suite locks its load-bearing behaviour:
 *
 *   - It fetches the announcement via GET /api/v1/announcements/{id} and renders
 *     the resolved title + body from the API payload.
 *   - On mount it fires the best-effort mark-read POST
 *     /api/v1/announcements/{id}/read (fire-and-forget, never blocks the UI).
 *   - When `acknowledgment_required` is true it shows an acknowledge button that
 *     drives the acknowledge mutation; once acknowledged the button is replaced
 *     by the done banner so the user cannot double-submit. When
 *     `acknowledgment_required` is false the button never renders.
 *
 * Mirrors VoteDetailScreen.test.tsx: a real QueryClientProvider backs the
 * `useQueryClient()` the screen calls, while the `useApi` module (useApiQuery,
 * useApiMutation, apiRequest) is mocked so each branch is driven directly. The
 * global react-i18next mock (src/test/setup.ts) resolves `t(key)` to the raw
 * key, so assertions target the i18n keys the screen renders.
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react-native';
import { AnnouncementDetailScreen } from './AnnouncementDetailScreen';

jest.mock('../../hooks/useApi', () => ({
  useApiQuery: jest.fn(),
  useApiMutation: jest.fn(),
  apiRequest: jest.fn(),
}));

const useApiMock = jest.requireMock('../../hooks/useApi');
const mockUseApiQuery = useApiMock.useApiQuery as jest.Mock;
const mockUseApiMutation = useApiMock.useApiMutation as jest.Mock;
const mockApiRequest = useApiMock.apiRequest as jest.Mock;

const ANNOUNCEMENT_ID = 'ann-1';

function detailResponse(overrides: Record<string, unknown> = {}) {
  return {
    announcement: {
      id: ANNOUNCEMENT_ID,
      title: 'Lift maintenance this weekend',
      content: 'The elevator in building A will be out of service on Saturday.',
      status: 'published',
      pinned: false,
      acknowledgment_required: false,
      comments_enabled: false,
      published_at: '2026-12-01T09:00:00Z',
      created_at: '2026-12-01T09:00:00Z',
      read_count: 3,
      acknowledged_count: 0,
      comment_count: 0,
      author_name: 'Building Manager',
      target_type: 'building',
      ...overrides,
    },
    attachments: [],
  };
}

const IDLE_MUTATION = {
  mutate: jest.fn(),
  isPending: false,
  isSuccess: false,
  isError: false,
  error: null,
};

async function renderScreen(
  props: Partial<React.ComponentProps<typeof AnnouncementDetailScreen>> = {}
) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return await render(
    <QueryClientProvider client={queryClient}>
      <AnnouncementDetailScreen announcementId={ANNOUNCEMENT_ID} onBack={jest.fn()} {...props} />
    </QueryClientProvider>
  );
}

describe('AnnouncementDetailScreen', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockUseApiMutation.mockReturnValue(IDLE_MUTATION);
    mockApiRequest.mockResolvedValue(undefined);
    mockUseApiQuery.mockReturnValue({ data: undefined, isLoading: false, error: null });
  });

  it('fetches the announcement from its REST detail endpoint', async () => {
    mockUseApiQuery.mockReturnValue({ data: detailResponse(), isLoading: false, error: null });
    await renderScreen();
    const paths = mockUseApiQuery.mock.calls.map((call) => String(call[1]));
    expect(paths.some((p) => p === `/api/v1/announcements/${ANNOUNCEMENT_ID}`)).toBe(true);
  });

  it('renders the title and body from the API payload', async () => {
    mockUseApiQuery.mockReturnValue({ data: detailResponse(), isLoading: false, error: null });
    await renderScreen();
    expect(screen.getByText('Lift maintenance this weekend')).toBeTruthy();
    expect(
      screen.getByText('The elevator in building A will be out of service on Saturday.')
    ).toBeTruthy();
  });

  it('fires the best-effort mark-read POST on mount', async () => {
    mockUseApiQuery.mockReturnValue({ data: detailResponse(), isLoading: false, error: null });
    await renderScreen();
    expect(mockApiRequest).toHaveBeenCalledWith(`/api/v1/announcements/${ANNOUNCEMENT_ID}/read`, {
      method: 'POST',
    });
  });

  it('renders the loading spinner while the detail query is pending', async () => {
    mockUseApiQuery.mockReturnValue({ data: undefined, isLoading: true, error: null });
    await renderScreen();
    expect(screen.getByText('common.loading')).toBeTruthy();
  });

  it('renders the error state when the detail query fails', async () => {
    mockUseApiQuery.mockReturnValue({
      data: undefined,
      isLoading: false,
      error: new Error('boom'),
    });
    await renderScreen();
    expect(screen.getByText('announcements.detail.loadError')).toBeTruthy();
  });

  it('does not show the acknowledge button when acknowledgment is not required', async () => {
    mockUseApiQuery.mockReturnValue({
      data: detailResponse({ acknowledgment_required: false }),
      isLoading: false,
      error: null,
    });
    await renderScreen();
    expect(screen.queryByText('announcements.detail.ackButton')).toBeNull();
  });

  it('drives the acknowledge mutation when the acknowledge button is pressed', async () => {
    const mutate = jest.fn();
    mockUseApiMutation.mockReturnValue({ ...IDLE_MUTATION, mutate });
    mockUseApiQuery.mockReturnValue({
      data: detailResponse({ acknowledgment_required: true }),
      isLoading: false,
      error: null,
    });
    await renderScreen();

    // The acknowledge mutation targets the acknowledge endpoint.
    const mutationPaths = mockUseApiMutation.mock.calls.map((call) => String(call[0]));
    expect(
      mutationPaths.some((p) => p === `/api/v1/announcements/${ANNOUNCEMENT_ID}/acknowledge`)
    ).toBe(true);

    await fireEvent.press(screen.getByText('announcements.detail.ackButton'));
    expect(mutate).toHaveBeenCalledTimes(1);
  });

  it('replaces the acknowledge button with the done banner once acknowledged', async () => {
    mockUseApiMutation.mockReturnValue({ ...IDLE_MUTATION, isSuccess: true });
    mockUseApiQuery.mockReturnValue({
      data: detailResponse({ acknowledgment_required: true }),
      isLoading: false,
      error: null,
    });
    await renderScreen();
    expect(screen.getByText('announcements.detail.ackDone')).toBeTruthy();
    expect(screen.queryByText('announcements.detail.ackButton')).toBeNull();
  });
});

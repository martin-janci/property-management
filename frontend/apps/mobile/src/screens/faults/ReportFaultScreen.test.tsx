/**
 * ReportFaultScreen — unit tests.
 *
 * Originally a regression guard for the bug where `handleSubmit` faked the
 * network call (code-review-mobile-rn-report-fault-fake-submit). Extended for
 * Story 4.1 (gap #970.6): offline fault queue + image-compression. The screen
 * now creates the fault via `apiRequest` directly so it can fall back to the
 * persisted offline queue, carrying a Story 2B.7 idempotency key so retries /
 * replays never duplicate.
 *
 * Covers:
 *   - Renders the building picker from the buildings query.
 *   - The buildings query carries the required `organization_id` and is gated
 *     on the tenant id.
 *   - Online submit fires `POST /api/v1/faults` with the form payload + an
 *     idempotency key; success Alert follows a 2xx.
 *   - Validation blocks submit (no building selected) — no request, no enqueue.
 *   - Offline submit enqueues the create instead of firing a request.
 *   - A failed request falls back to the queue, reusing the SAME idempotency
 *     key it attempted with (no duplicate across the retry).
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react-native';
import { Alert } from 'react-native';
import { ReportFaultScreen } from './ReportFaultScreen';

// --- Mocks ---

jest.mock('../../hooks/useApi', () => ({
  useApiQuery: jest.fn(),
  useTenantId: jest.fn(),
  apiRequest: jest.fn(),
  // Mirror the real `ApiError` (useApi.ts) so tests can simulate a status-
  // carrying HTTP failure and the screen's `instanceof ApiError` branch fires.
  ApiError: class ApiError extends Error {
    status: number;
    constructor(status: number, message: string) {
      super(message);
      this.name = 'ApiError';
      this.status = status;
    }
  },
}));

jest.mock('../../hooks', () => ({
  useOfflineSupport: jest.fn(),
}));

// The presigned photo-upload pipeline (issue #2999) is unit-tested in
// faultAttachments.test.ts; here we mock it and assert the screen drives it with
// the new fault id and reacts to its outcome.
jest.mock('./faultAttachments', () => ({
  uploadFaultPhotos: jest.fn(),
}));

const FIXED_KEY = 'idem-test-key';
jest.mock('../../utils', () => ({
  generateIdempotencyKey: () => FIXED_KEY,
  compressImagesIfNeeded: jest.fn(async (uris: string[]) => ({
    uris,
    originalBytes: 0,
    finalBytes: 0,
    compressed: false,
    stillOverLimit: false,
  })),
  bytesToMb: (bytes: number) => String(bytes),
}));

// Expo native modules touched by the screen — stub so the import graph resolves.
jest.mock('expo-image-picker', () => ({
  requestCameraPermissionsAsync: jest.fn(),
  requestMediaLibraryPermissionsAsync: jest.fn(),
  launchCameraAsync: jest.fn(),
  launchImageLibraryAsync: jest.fn(),
}));
jest.mock('expo-location', () => ({
  requestForegroundPermissionsAsync: jest.fn(),
  getCurrentPositionAsync: jest.fn(),
  reverseGeocodeAsync: jest.fn(),
}));

const useApiMock = jest.requireMock('../../hooks/useApi');
const mockUseApiQuery = useApiMock.useApiQuery as jest.Mock;
const mockUseTenantId = useApiMock.useTenantId as jest.Mock;
const mockApiRequest = useApiMock.apiRequest as jest.Mock;
const mockUseOfflineSupport = jest.requireMock('../../hooks').useOfflineSupport as jest.Mock;
const mockUploadFaultPhotos = jest.requireMock('./faultAttachments').uploadFaultPhotos as jest.Mock;
const ApiError = useApiMock.ApiError as new (status: number, message: string) => Error;

// --- Helpers ---

const TENANT_ID = 'org-7f3c';

const BUILDINGS = [
  { id: 'b-1', name: 'Lipová Residence', street: 'Lipová 5', city: 'Bratislava' },
  { id: 'b-2', name: 'Cottage 12', street: 'Záhradná 12', city: 'Pezinok' },
];

const EXPECTED_PAYLOAD = {
  building_id: 'b-1',
  title: 'Leaking pipe',
  description: 'Water is leaking from the ceiling in the hallway near unit 3.',
  category: 'plumbing',
  priority: 'medium',
  location_description: '3rd floor',
  idempotency_key: FIXED_KEY,
};

let addToQueue: jest.Mock;

function setConnectivity(isConnected: boolean) {
  mockUseOfflineSupport.mockReturnValue({
    isConnected,
    isInternetReachable: isConnected,
    addToQueue,
  });
}

async function renderScreen(props: React.ComponentProps<typeof ReportFaultScreen> = {}) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return await render(
    <QueryClientProvider client={queryClient}>
      <ReportFaultScreen {...props} />
    </QueryClientProvider>
  );
}

/** Fill all required fields with valid values, selecting the first building. */
async function fillValidForm() {
  await fireEvent.press(screen.getByText('Lipová Residence'));
  await fireEvent.changeText(
    screen.getByPlaceholderText('faults.titlePlaceholder'),
    'Leaking pipe'
  );
  await fireEvent.changeText(
    screen.getByPlaceholderText('faults.descriptionPlaceholder'),
    'Water is leaking from the ceiling in the hallway near unit 3.'
  );
  await fireEvent.changeText(
    screen.getByPlaceholderText('faults.locationPlaceholder'),
    '3rd floor'
  );
  // Category chips are i18n'd; under the key-returning test mock the Plumbing
  // chip renders its key.
  await fireEvent.press(screen.getByText('faults.categoryPlumbing'));
}

// --- Tests ---

describe('ReportFaultScreen', () => {
  let alertSpy: jest.SpyInstance;

  beforeEach(() => {
    jest.clearAllMocks();
    addToQueue = jest.fn().mockResolvedValue(undefined);
    mockApiRequest.mockResolvedValue({ id: 'fault-1', message: 'ok' });
    mockUploadFaultPhotos.mockResolvedValue({ total: 1, uploaded: 1, failed: 0 });
    mockUseTenantId.mockReturnValue({ tenantId: TENANT_ID, isLoading: false });
    mockUseApiQuery.mockReturnValue({
      data: { buildings: BUILDINGS },
      isLoading: false,
      error: null,
    });
    setConnectivity(true);
    alertSpy = jest.spyOn(Alert, 'alert').mockImplementation(() => {});
  });

  afterEach(() => {
    alertSpy.mockRestore();
  });

  it('renders the building picker from the buildings query', async () => {
    await renderScreen();
    expect(screen.getByText('Lipová Residence')).toBeTruthy();
    expect(screen.getByText('Cottage 12')).toBeTruthy();
  });

  it('fires POST /api/v1/faults with the form payload (incl. idempotency key) when online', async () => {
    await renderScreen();
    await fillValidForm();
    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() => expect(mockApiRequest).toHaveBeenCalledTimes(1));
    expect(mockApiRequest).toHaveBeenCalledWith('/api/v1/faults', {
      method: 'POST',
      body: EXPECTED_PAYLOAD,
    });
    expect(addToQueue).not.toHaveBeenCalled();
  });

  it('shows the success Alert after a 2xx and does not enqueue', async () => {
    const onSuccess = jest.fn();
    await renderScreen({ onSuccess });
    await fillValidForm();
    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith(
        'common.done',
        'faults.successSubmit',
        expect.any(Array)
      )
    );
    expect(addToQueue).not.toHaveBeenCalled();
  });

  it('queries buildings with the required organization_id and keys the cache on it', async () => {
    await renderScreen();

    const buildingsCall = mockUseApiQuery.mock.calls.find(
      ([key]) => Array.isArray(key) && key[0] === 'buildings'
    );
    expect(buildingsCall).toBeDefined();

    const [queryKey, path] = buildingsCall as [readonly unknown[], string];
    expect(path).toBe(`/api/v1/buildings?organization_id=${TENANT_ID}`);
    expect(queryKey).toContain(TENANT_ID);
  });

  it('holds the buildings query disabled until the tenant id resolves', async () => {
    mockUseTenantId.mockReturnValue({ tenantId: null, isLoading: true });
    await renderScreen();

    const buildingsCall = mockUseApiQuery.mock.calls.find(
      ([key]) => Array.isArray(key) && key[0] === 'buildings'
    );
    expect(buildingsCall).toBeDefined();
    const [, , options] = buildingsCall as [readonly unknown[], string, { enabled?: boolean }];
    expect(options.enabled).toBe(false);
    expect(screen.getByText('faults.loadingBuildings')).toBeTruthy();
  });

  it('does not submit or enqueue when no building is selected', async () => {
    await renderScreen();
    await fireEvent.changeText(
      screen.getByPlaceholderText('faults.titlePlaceholder'),
      'Leaking pipe'
    );
    await fireEvent.changeText(
      screen.getByPlaceholderText('faults.descriptionPlaceholder'),
      'Water is leaking from the ceiling in the hallway near unit 3.'
    );
    await fireEvent.changeText(
      screen.getByPlaceholderText('faults.locationPlaceholder'),
      '3rd floor'
    );
    await fireEvent.press(screen.getByText('faults.categoryPlumbing'));

    await fireEvent.press(screen.getByText('faults.submitButton'));
    expect(mockApiRequest).not.toHaveBeenCalled();
    expect(addToQueue).not.toHaveBeenCalled();
    expect(screen.getByText('faults.selectBuilding')).toBeTruthy();
  });

  it('enqueues the create instead of firing a request when offline', async () => {
    setConnectivity(false);
    await renderScreen();
    await fillValidForm();
    // Offline the button label switches to the "save & sync later" copy.
    await fireEvent.press(screen.getByText('faults.submitButtonOffline'));

    await waitFor(() => expect(addToQueue).toHaveBeenCalledTimes(1));
    expect(addToQueue).toHaveBeenCalledWith({
      type: 'CREATE',
      endpoint: '/api/v1/faults',
      method: 'POST',
      body: EXPECTED_PAYLOAD,
    });
    expect(mockApiRequest).not.toHaveBeenCalled();
    expect(alertSpy).toHaveBeenCalledWith(
      'faults.queuedTitle',
      'faults.queuedMessage',
      expect.any(Array)
    );
  });

  /** Attach one gallery photo to the (already-filled) form. */
  async function attachOnePhoto(uri = 'file:///leak-1.jpg') {
    const pickerMock = jest.requireMock('expo-image-picker');
    pickerMock.requestMediaLibraryPermissionsAsync.mockResolvedValue({ status: 'granted' });
    pickerMock.launchImageLibraryAsync.mockResolvedValue({
      canceled: false,
      assets: [{ uri }],
    });
    // Attach from the gallery, then wait until the photo renders (the '✕' remove
    // control only appears once the photo state has settled).
    await fireEvent.press(screen.getByText('faults.galleryButton'));
    await waitFor(() => expect(screen.getByText('✕')).toBeTruthy());
  }

  it('uploads picked photos via the presigned pipeline after an online create (#2999)', async () => {
    // Regression: photos used to be dropped silently after create. They must now
    // be uploaded — the screen creates the fault, then hands the picked URIs to
    // uploadFaultPhotos keyed on the NEW fault id.
    const onSuccess = jest.fn();
    await renderScreen({ onSuccess });
    await fillValidForm();
    await attachOnePhoto();

    await fireEvent.press(screen.getByText('faults.submitButton'));

    // The fault is created online, then its photos are uploaded against its id.
    await waitFor(() => expect(mockApiRequest).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(mockUploadFaultPhotos).toHaveBeenCalledTimes(1));
    expect(mockUploadFaultPhotos).toHaveBeenCalledWith('fault-1', ['file:///leak-1.jpg']);

    // With every photo attached, the success alert reflects that (not the
    // "photos not attached" warning).
    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith(
        'common.done',
        'faults.successSubmitWithPhotos',
        expect.any(Array)
      )
    );
    expect(alertSpy).not.toHaveBeenCalledWith(
      'faults.photosNotUploadedTitle',
      'faults.photosNotUploadedWarning',
      expect.any(Array)
    );
    expect(addToQueue).not.toHaveBeenCalled();
  });

  it('warns with a partial-upload message when some photos fail to upload', async () => {
    mockUploadFaultPhotos.mockResolvedValue({ total: 2, uploaded: 1, failed: 1 });
    await renderScreen();
    await fillValidForm();
    await attachOnePhoto();

    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith(
        'faults.photosPartialTitle',
        'faults.photosPartialWarning',
        expect.any(Array)
      )
    );
  });

  it('warns that photos were not uploaded when every upload fails', async () => {
    mockUploadFaultPhotos.mockResolvedValue({ total: 1, uploaded: 0, failed: 1 });
    await renderScreen();
    await fillValidForm();
    await attachOnePhoto();

    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith(
        'faults.photosNotUploadedTitle',
        'faults.photosNotUploadedWarning',
        expect.any(Array)
      )
    );
  });

  it('does not upload photos on the offline-queued path and warns they were dropped', async () => {
    // Offline: the create is only queued (no fault id exists yet), so photos
    // can't be uploaded — the user is warned rather than led to believe they
    // were attached.
    setConnectivity(false);
    await renderScreen();
    await fillValidForm();
    await attachOnePhoto();

    await fireEvent.press(screen.getByText('faults.submitButtonOffline'));

    await waitFor(() => expect(addToQueue).toHaveBeenCalledTimes(1));
    expect(mockUploadFaultPhotos).not.toHaveBeenCalled();
    expect(alertSpy).toHaveBeenCalledWith(
      'faults.photosNotUploadedTitle',
      'faults.photosNotUploadedWarning',
      expect.any(Array)
    );
  });

  it('falls back to the queue on request failure, reusing the attempted idempotency key', async () => {
    mockApiRequest.mockRejectedValueOnce(new Error('network down'));
    await renderScreen();
    await fillValidForm();
    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() => expect(addToQueue).toHaveBeenCalledTimes(1));

    const attemptedKey = mockApiRequest.mock.calls[0][1].body.idempotency_key;
    const queuedKey = addToQueue.mock.calls[0][0].body.idempotency_key;
    // Same key on the attempt and the queued replay → the idempotent backend
    // returns the existing fault rather than inserting a duplicate.
    expect(queuedKey).toBe(attemptedKey);
    expect(alertSpy).toHaveBeenCalledWith(
      'faults.queuedTitle',
      'faults.queuedOnErrorMessage',
      expect.any(Array)
    );
  });

  it('surfaces a failure (no false "saved") and does NOT queue on a permanent 4xx', async () => {
    // A permission/validation error — a 4xx that can never succeed on replay
    // (403 forbidden here) — must be reported as a failure. The bug: it was
    // queued like a transient error, which showed the "saved / will sync"
    // confirmation (and fired onSuccess) for a report the server permanently
    // rejected; the offline queue then dropped it silently on replay, so the
    // reporter believed the fault was filed when it never was
    // (code-review-mobile-rn-reportfault-perm-4xx-false-saved).
    mockApiRequest.mockRejectedValueOnce(new ApiError(403, 'Forbidden'));
    const onSuccess = jest.fn();
    await renderScreen({ onSuccess });
    await fillValidForm();
    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith('common.error', 'faults.submitRejected')
    );
    // Not queued, no "saved/queued" confirmation, and onSuccess never ran.
    expect(addToQueue).not.toHaveBeenCalled();
    expect(onSuccess).not.toHaveBeenCalled();
    expect(alertSpy).not.toHaveBeenCalledWith(
      'faults.queuedTitle',
      expect.anything(),
      expect.anything()
    );
  });

  it('still queues a RETRYABLE 4xx (429) for replay rather than failing', async () => {
    // 401/408/429 are recoverable (token refresh / timeout / backoff), so they
    // stay on the offline-first queue path — only a PERMANENT 4xx is surfaced
    // as a failure.
    mockApiRequest.mockRejectedValueOnce(new ApiError(429, 'Too Many Requests'));
    await renderScreen();
    await fillValidForm();
    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() => expect(addToQueue).toHaveBeenCalledTimes(1));
    expect(alertSpy).toHaveBeenCalledWith(
      'faults.queuedTitle',
      'faults.queuedOnErrorMessage',
      expect.any(Array)
    );
    expect(alertSpy).not.toHaveBeenCalledWith('common.error', 'faults.submitRejected');
  });

  it('surfaces an error alert when the offline enqueue fails (no silent loss)', async () => {
    // addToQueue now propagates a storage-write failure instead of swallowing
    // it (code-review-mobile-rn-queue-swallow-error). The offline branch must
    // surface that to the reporter rather than leaving an unhandled rejection
    // with no feedback — the report was NOT saved.
    setConnectivity(false);
    addToQueue.mockRejectedValueOnce(new Error('QuotaExceededError'));
    await renderScreen();
    await fillValidForm();

    await fireEvent.press(screen.getByText('faults.submitButtonOffline'));

    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith('common.error', 'faults.submitFailed')
    );
    // No false "queued" success alert when the write actually failed.
    expect(alertSpy).not.toHaveBeenCalledWith(
      'faults.queuedTitle',
      expect.anything(),
      expect.anything()
    );
  });

  it('surfaces an error alert when the online-fallback enqueue also fails', async () => {
    // Online request fails mid-flight → fall back to the queue; if that enqueue
    // also fails it must alert, not re-throw into an unhandled rejection.
    mockApiRequest.mockRejectedValueOnce(new Error('network down'));
    addToQueue.mockRejectedValueOnce(new Error('QuotaExceededError'));
    await renderScreen();
    await fillValidForm();

    await fireEvent.press(screen.getByText('faults.submitButton'));

    await waitFor(() =>
      expect(alertSpy).toHaveBeenCalledWith('common.error', 'faults.submitFailed')
    );
  });
});

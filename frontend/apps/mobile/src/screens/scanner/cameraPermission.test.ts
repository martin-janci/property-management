/**
 * requestCameraAccess — unit tests (permission-denied path).
 *
 * Regression guard for the code-review finding
 * (code-review-mobile-rn-qrscan-no-consumer-no-camera): the QR scanner had no
 * camera-permission handling. This pins the request/denied contract:
 *   - a granted permission returns 'granted' and does NOT fire the denied
 *     side-effect (the Alert), and
 *   - a declined permission returns 'denied' and DOES fire it, so the screen
 *     surfaces the denial instead of a silent dead camera.
 *
 * Environment-independent (pure function, injected requester) — the mobile
 * render-layer suite is flaky under jest-expo@56 / react-native (#2951), so the
 * guard lives here rather than in a screen render test.
 */
import { requestCameraAccess } from './cameraPermission';

describe('requestCameraAccess', () => {
  it('returns granted and does not fire the denied handler when permission is granted', async () => {
    const onDenied = jest.fn();
    const request = jest.fn().mockResolvedValue({ status: 'granted' });

    const outcome = await requestCameraAccess(onDenied, request);

    expect(outcome).toBe('granted');
    expect(onDenied).not.toHaveBeenCalled();
  });

  it('returns denied and fires the denied handler when permission is declined', async () => {
    const onDenied = jest.fn();
    const request = jest.fn().mockResolvedValue({ status: 'denied' });

    const outcome = await requestCameraAccess(onDenied, request);

    expect(outcome).toBe('denied');
    expect(onDenied).toHaveBeenCalledTimes(1);
  });

  it('treats an undetermined / never-ask-again status as denied', async () => {
    const onDenied = jest.fn();
    const request = jest.fn().mockResolvedValue({ status: 'undetermined' });

    const outcome = await requestCameraAccess(onDenied, request);

    expect(outcome).toBe('denied');
    expect(onDenied).toHaveBeenCalledTimes(1);
  });
});

/**
 * Camera-permission request/denied handling for the QR scanner.
 *
 * Code-review finding (code-review-mobile-rn-qrscan-no-consumer-no-camera):
 * the scanner had no camera-permission handling. This is the pure, injectable
 * core of that handling — it uses the same `expo-image-picker` permission flow
 * the meter / fault photo screens use (no new native dependency) and reports
 * the outcome so the screen can render a granted / denied state.
 *
 * Kept as a pure function (the request + the on-denied side-effect are both
 * injectable) so the permission-denied path has an environment-independent
 * unit test — the mobile render-layer suite is flaky under jest-expo@56 /
 * react-native (#2951), so screen glue is thin and the guard lives here.
 */
import * as ImagePicker from 'expo-image-picker';

export type CameraPermissionOutcome = 'granted' | 'denied';

/**
 * Request camera access. On anything other than `granted`, invoke `onDenied`
 * (the screen shows an Alert) and report `'denied'`.
 *
 * @param onDenied side-effect to run when permission is not granted.
 * @param request  permission requester — defaults to expo-image-picker;
 *                 injectable for tests.
 */
export async function requestCameraAccess(
  onDenied: () => void,
  request: () => Promise<{ status: string }> = ImagePicker.requestCameraPermissionsAsync
): Promise<CameraPermissionOutcome> {
  const { status } = await request();
  if (status !== 'granted') {
    onDenied();
    return 'denied';
  }
  return 'granted';
}

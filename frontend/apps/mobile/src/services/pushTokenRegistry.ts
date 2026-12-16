/**
 * In-memory record of the native FCM/APNs token this app process registered
 * with the api-server (`POST /api/v1/users/me/push-tokens`).
 *
 * `usePushNotifications` keeps the token in hook state, which `AuthContext`
 * cannot reach — so logout never removed the server-side row and the device
 * kept receiving the signed-out user's pushes. The hook records the token here
 * once the backend accepts it; `AuthContext.logout()` reads it to DELETE the
 * registration. Deliberately dependency-free (no `expo-notifications` import)
 * so the auth layer can use it without pulling in native modules.
 *
 * Memory-only is enough: the app re-registers on every authenticated launch.
 */
let registeredPushToken: string | null = null;

/** Record (or clear, with `null`) the token the backend currently holds. */
export function rememberRegisteredPushToken(token: string | null): void {
  registeredPushToken = token;
}

/** The token registered with the backend in this process, if any. */
export function getRegisteredPushToken(): string | null {
  return registeredPushToken;
}

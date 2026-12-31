/**
 * Deep link handling for QR codes and external links.
 *
 * Epic 49 - Story 49.3: QR Code Scanning
 * gap-85-3: extended to accept HTTPS universal links (iOS) / App Links
 *           (Android) in addition to the legacy `ppt://` custom scheme.
 */
import { Linking } from 'react-native';
import { normalizeLinkUrl } from './universalLinks';

/**
 * Deep link route configuration.
 */
export interface DeepLinkRoute {
  /** Screen name in the app */
  screen: string;
  /** Path pattern (e.g., 'faults/:id') */
  pattern: string;
  /** Parameter names */
  params?: string[];
  /** Whether authentication is required */
  requiresAuth: boolean;
}

/**
 * Registered deep link routes.
 */
const DEEP_LINK_ROUTES: DeepLinkRoute[] = [
  { screen: 'Dashboard', pattern: 'dashboard', requiresAuth: true },
  { screen: 'Faults', pattern: 'faults', requiresAuth: true },
  { screen: 'Faults', pattern: 'faults/:id', params: ['id'], requiresAuth: true },
  { screen: 'ReportFault', pattern: 'fault/report', requiresAuth: true },
  { screen: 'Announcements', pattern: 'announcements', requiresAuth: true },
  { screen: 'Announcements', pattern: 'announcements/:id', params: ['id'], requiresAuth: true },
  { screen: 'Voting', pattern: 'voting', requiresAuth: true },
  { screen: 'Voting', pattern: 'voting/:id', params: ['id'], requiresAuth: true },
  { screen: 'Documents', pattern: 'documents', requiresAuth: true },
  { screen: 'Documents', pattern: 'documents/:id', params: ['id'], requiresAuth: true },
  { screen: 'Outages', pattern: 'outages', requiresAuth: true },
  { screen: 'Outages', pattern: 'outages/:id', params: ['id'], requiresAuth: true },
  { screen: 'Messages', pattern: 'messages', requiresAuth: true },
  { screen: 'Messages', pattern: 'messages/:id', params: ['id'], requiresAuth: true },
  { screen: 'Settings', pattern: 'settings', requiresAuth: true },
  { screen: 'WidgetSettings', pattern: 'settings/widgets', requiresAuth: true },
];

/**
 * Parsed deep link result.
 */
export interface ParsedDeepLink {
  /** Whether the link was successfully parsed */
  success: boolean;
  /** Target screen */
  screen?: string;
  /** Route parameters */
  params?: Record<string, string>;
  /** Query parameters */
  query?: Record<string, string>;
  /** Whether auth is required */
  requiresAuth?: boolean;
  /** Error message if parsing failed */
  error?: string;
}

/**
 * Parse a deep link URL.
 */
export function parseDeepLink(url: string): ParsedDeepLink {
  try {
    // Accept both the legacy `ppt://` custom scheme and HTTPS universal links
    // (iOS) / App Links (Android). `normalizeLinkUrl` returns the canonical
    // `<path>?<query>` form, or null when the URL is not one this app owns.
    const normalized = normalizeLinkUrl(url);
    if (normalized === null) {
      return { success: false, error: 'Not a PPT deep link' };
    }

    const [rawPath, rawQuery] = normalized.split('?', 2);
    const path = rawPath.split('/').filter(Boolean).join('/');
    const searchParams = new URLSearchParams(rawQuery ?? '');

    // Find matching route
    for (const route of DEEP_LINK_ROUTES) {
      const match = matchRoute(path, route.pattern, route.params);
      if (match) {
        // Extract query parameters
        const query: Record<string, string> = {};
        searchParams.forEach((value, key) => {
          query[key] = value;
        });

        return {
          success: true,
          screen: route.screen,
          params: match,
          query: Object.keys(query).length > 0 ? query : undefined,
          requiresAuth: route.requiresAuth,
        };
      }
    }

    return { success: false, error: `Unknown route: ${path}` };
  } catch {
    return { success: false, error: 'Invalid URL format' };
  }
}

/**
 * URL-decode a captured path segment.
 *
 * Path params arrive percent-encoded: `normalizeLinkUrl` derives the path from
 * `new URL(url).pathname`, which preserves percent-encoding (unlike the query
 * string, which `URLSearchParams` decodes for us). Without decoding here, an
 * encoded id or slug (e.g. `doc%20123`, or an `%2F`-escaped slash) would reach
 * in-app screens still percent-encoded and fail to match the real resource.
 *
 * Falls back to the raw segment when it is not valid percent-encoding (a lone
 * `%` makes `decodeURIComponent` throw) so a malformed escape doesn't fail the
 * whole parse.
 */
function decodePathParam(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/**
 * Match a path against a route pattern.
 */
function matchRoute(
  path: string,
  pattern: string,
  paramNames?: string[]
): Record<string, string> | null {
  const pathParts = path.split('/');
  const patternParts = pattern.split('/');

  if (pathParts.length !== patternParts.length) {
    return null;
  }

  const params: Record<string, string> = {};
  let paramIndex = 0;

  for (let i = 0; i < patternParts.length; i++) {
    const patternPart = patternParts[i];
    const pathPart = pathParts[i];

    if (patternPart.startsWith(':')) {
      // Parameter
      const paramName = paramNames?.[paramIndex] ?? patternPart.substring(1);
      params[paramName] = decodePathParam(pathPart);
      paramIndex++;
    } else if (patternPart !== pathPart) {
      return null;
    }
  }

  return params;
}

/**
 * Create a deep link URL.
 */
export function createDeepLink(
  screen: string,
  params?: Record<string, string>,
  query?: Record<string, string>
): string {
  // Find a route for the screen. When the caller supplies params (e.g. an
  // entity `id` from a tapped push), prefer the route whose `params` cover
  // those keys so we build the *detail* path (`announcements/:id`) rather than
  // the bare list path (`announcements`) — otherwise the id is silently
  // dropped and the tap always lands on the list screen.
  const paramKeys = params ? Object.keys(params).filter((k) => params[k]) : [];
  const route =
    (paramKeys.length > 0
      ? DEEP_LINK_ROUTES.find(
          (r) => r.screen === screen && paramKeys.every((k) => r.params?.includes(k))
        )
      : undefined) ?? DEEP_LINK_ROUTES.find((r) => r.screen === screen);

  if (!route) {
    // Default to simple path
    let url = `ppt://${screen.toLowerCase()}`;
    if (query && Object.keys(query).length > 0) {
      url += `?${new URLSearchParams(query).toString()}`;
    }
    return url;
  }

  // Build path with parameters
  let path = route.pattern;
  if (params && route.params) {
    for (const paramName of route.params) {
      if (params[paramName]) {
        path = path.replace(`:${paramName}`, params[paramName]);
      }
    }
  }

  let url = `ppt://${path}`;
  if (query && Object.keys(query).length > 0) {
    url += `?${new URLSearchParams(query).toString()}`;
  }

  return url;
}

/**
 * Handle an incoming deep link.
 */
export type DeepLinkHandler = (link: ParsedDeepLink) => void;

/**
 * Deep link listener manager.
 */
export class DeepLinkManager {
  private handlers: Set<DeepLinkHandler> = new Set();
  private pendingLink: ParsedDeepLink | null = null;
  /**
   * The user the queued {@link pendingLink} is reserved for, or `null` when it
   * was captured with no prior user (claimable by the first user to sign in).
   *
   * Security (shared-device): a deep-link intent captured for one account must
   * never cross a user boundary. A link reserved for user A is dropped rather
   * than dispatched when a *different* user B authenticates, so a pending
   * `ppt://faults/<id>` tapped under A's session can't auto-navigate B into a
   * resource A was directed to.
   */
  private pendingLinkUserId: string | null = null;
  private isAuthenticated = false;
  /**
   * The most recently authenticated user id. Survives logout on purpose so a
   * link queued *after* logout is reserved for the account that was just
   * signed in — not handed to whoever signs in next on a shared device.
   */
  private lastUserId: string | null = null;
  /**
   * The `'url'` event subscription. Kept so re-initialisation and teardown can
   * remove the previous listener instead of leaking it (a discarded
   * subscription keeps firing, so a second `initialize()` would stack a second
   * listener and double-dispatch every incoming URL).
   */
  private urlSubscription: ReturnType<typeof Linking.addEventListener> | null = null;

  /**
   * Initialize deep link handling.
   *
   * Idempotent: calling `initialize()` again removes the previous `'url'`
   * listener before registering a fresh one, so listeners never stack and
   * `handleUrl` fires exactly once per incoming URL.
   */
  async initialize(): Promise<void> {
    // Drop any listener from a previous initialize() so we don't stack them.
    this.urlSubscription?.remove();
    this.urlSubscription = null;

    // Handle initial URL (app opened via deep link)
    const initialUrl = await Linking.getInitialURL();
    if (initialUrl) {
      this.handleUrl(initialUrl);
    }

    // Listen for incoming deep links
    this.urlSubscription = Linking.addEventListener('url', (event) => {
      this.handleUrl(event.url);
    });
  }

  /**
   * Tear down deep link handling: remove the `'url'` listener.
   *
   * Safe to call multiple times and before `initialize()`.
   */
  cleanup(): void {
    this.urlSubscription?.remove();
    this.urlSubscription = null;
  }

  /**
   * Set authentication state.
   *
   * @param isAuthenticated whether a user is now signed in.
   * @param userId the signed-in user's id (when `isAuthenticated`), used to key
   *   the queued {@link pendingLink} so it cannot cross a user boundary on a
   *   shared device. Omit / pass `null` when the id is unavailable.
   */
  setAuthenticated(isAuthenticated: boolean, userId: string | null = null): void {
    this.isAuthenticated = isAuthenticated;

    if (!isAuthenticated) {
      // Logout / auth lost. Drop any queued deep link so a pre-logout intent
      // can never be inherited by the next user to sign in (shared device).
      // `lastUserId` is deliberately retained: a link queued after this logout
      // stays reserved for the account that just left, not the next one in.
      this.pendingLink = null;
      this.pendingLinkUserId = null;
      return;
    }

    // Authenticated: remember who, so links queued later (while logged out) are
    // reserved for this user.
    this.lastUserId = userId;

    // Process the pending link, but only when it is unreserved (`null`, e.g.
    // captured on a fresh device before any login) or reserved for the user who
    // just authenticated. A link reserved for a *different* user is dropped
    // rather than leaked across the boundary.
    if (this.pendingLink) {
      const reservedFor = this.pendingLinkUserId;
      const link = this.pendingLink;
      this.pendingLink = null;
      this.pendingLinkUserId = null;
      if (reservedFor === null || reservedFor === userId) {
        this.dispatchLink(link);
      }
    }
  }

  /**
   * Register a deep link handler.
   */
  addHandler(handler: DeepLinkHandler): () => void {
    this.handlers.add(handler);
    return () => this.handlers.delete(handler);
  }

  /**
   * Handle a URL.
   */
  private handleUrl(url: string): void {
    const parsed = parseDeepLink(url);

    if (!parsed.success) {
      // Note: In production, integrate with a proper logging service (e.g., Sentry, LogRocket)
      // for centralized error tracking and monitoring. Console logs are development-only.
      if (__DEV__) {
        console.warn('Failed to parse deep link:', parsed.error);
      }
      return;
    }

    if (parsed.requiresAuth && !this.isAuthenticated) {
      // Queue for after authentication, reserved for the most recently
      // signed-in user so a shared device can't hand it to a different account
      // (see setAuthenticated / pendingLinkUserId).
      this.pendingLink = parsed;
      this.pendingLinkUserId = this.lastUserId;
      return;
    }

    this.dispatchLink(parsed);
  }

  /**
   * Dispatch a link to handlers.
   */
  private dispatchLink(link: ParsedDeepLink): void {
    for (const handler of this.handlers) {
      handler(link);
    }
  }

  /**
   * Get pending link (for showing after login).
   */
  getPendingLink(): ParsedDeepLink | null {
    return this.pendingLink;
  }

  /**
   * Clear pending link.
   */
  clearPendingLink(): void {
    this.pendingLink = null;
    this.pendingLinkUserId = null;
  }
}

/**
 * Singleton instance.
 */
export const deepLinkManager = new DeepLinkManager();

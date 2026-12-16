/**
 * Lightweight, transport-agnostic analytics event bus for ppt-web.
 *
 * Mirror of `admin-web/src/lib/analytics.ts` (issue #2530). The two apps are
 * separate Vite bundles and cannot cross-import, so each keeps its own copy of
 * this dependency-free bus. Keep the shape (and the `signup.*` event schema in
 * `features/auth/analytics.ts`) in sync with admin-web so the data team sees a
 * single funnel.
 *
 * The app has no bundled analytics SDK (PostHog / Segment / GA are injected at
 * deploy time, if at all). This module gives feature code a single,
 * dependency-free `trackEvent` entry point that:
 *
 *   1. pushes a GTM-style record onto `window.dataLayer` when one is present
 *      (the deploy-time tag manager consumes it), and
 *   2. fans the event out to any in-process sinks registered via
 *      `registerAnalyticsSink` (used by tests and by future in-app dashboards).
 *
 * Analytics must never break the UX: every sink call is wrapped so a throwing
 * sink can't bubble into a React event handler.
 */

export interface AnalyticsEvent {
  /** Dot-namespaced event name, e.g. `signup.registration_submitted`. */
  event: string;
  /** Arbitrary, JSON-serialisable event properties. */
  properties: Record<string, unknown>;
  /** ISO-8601 capture timestamp. */
  timestamp: string;
}

export type AnalyticsSink = (event: AnalyticsEvent) => void;

const sinks = new Set<AnalyticsSink>();

/**
 * Register an in-process analytics sink. Returns an unsubscribe function.
 */
export function registerAnalyticsSink(sink: AnalyticsSink): () => void {
  sinks.add(sink);
  return () => {
    sinks.delete(sink);
  };
}

/** Test/reset hook — drops all registered in-process sinks. */
export function __clearAnalyticsSinks(): void {
  sinks.clear();
}

interface DataLayerWindow {
  dataLayer?: unknown[];
}

/**
 * Emit an analytics event. Safe to call from any render/event-handler path —
 * it never throws.
 */
export function trackEvent(event: string, properties: Record<string, unknown> = {}): void {
  const payload: AnalyticsEvent = {
    event,
    properties,
    timestamp: new Date().toISOString(),
  };

  // 1. GTM-style dataLayer (deploy-time tag manager), if present.
  //    `event` and `timestamp` are reserved top-level keys of the dataLayer
  //    record, so they are spread LAST — a caller property named `event` or
  //    `timestamp` must never clobber the canonical values the data team's tag
  //    manager keys the cross-app funnel on.
  try {
    const dl = (globalThis as DataLayerWindow).dataLayer;
    if (Array.isArray(dl)) {
      dl.push({ ...properties, event, timestamp: payload.timestamp });
    }
  } catch {
    // Never let analytics transport break the caller.
  }

  // 2. In-process sinks.
  for (const sink of sinks) {
    try {
      sink(payload);
    } catch {
      // Swallow — a broken sink must not break the UX.
    }
  }
}

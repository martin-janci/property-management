/**
 * Unit tests for the core ppt-web analytics bus (`lib/analytics.ts`).
 *
 * Locks in the reserved-key guarantee: the canonical `event` / `timestamp`
 * fields of the GTM `window.dataLayer` record are authoritative and can never
 * be clobbered by a caller-supplied property of the same name (regression for
 * the analytics-dataLayer collision — `code-review-ppt-web-core-analytics-datalayer-collision`).
 */
/// <reference types="vitest/globals" />
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  __clearAnalyticsSinks,
  type AnalyticsEvent,
  registerAnalyticsSink,
  trackEvent,
} from './analytics';

let captured: AnalyticsEvent[];

beforeEach(() => {
  captured = [];
  registerAnalyticsSink((e) => captured.push(e));
});

afterEach(() => {
  __clearAnalyticsSinks();
  (globalThis as { dataLayer?: unknown[] }).dataLayer = undefined;
});

describe('core analytics bus — dataLayer reserved keys', () => {
  it('keeps the canonical event name even when a caller passes an `event` property', () => {
    (globalThis as { dataLayer?: unknown[] }).dataLayer = [];
    // A caller that puts the reserved key `event` in properties must NOT be
    // able to overwrite the real event name in the GTM dataLayer record.
    trackEvent('signup.logged_in', { event: 'attacker.overwrite', method: 'sso' });

    const dl = (globalThis as { dataLayer?: Array<Record<string, unknown>> }).dataLayer;
    expect(dl).toHaveLength(1);
    expect(dl?.[0].event).toBe('signup.logged_in');
    expect(dl?.[0].method).toBe('sso');
  });

  it('keeps the canonical capture timestamp even when a caller passes a `timestamp` property', () => {
    (globalThis as { dataLayer?: unknown[] }).dataLayer = [];
    trackEvent('signup.logged_in', { timestamp: 'not-a-real-timestamp' });

    const dl = (globalThis as { dataLayer?: Array<Record<string, unknown>> }).dataLayer;
    expect(dl).toHaveLength(1);
    expect(dl?.[0].timestamp).not.toBe('not-a-real-timestamp');
    expect(dl?.[0].timestamp).toEqual(expect.any(String));
  });

  it('mirrors a normal event onto the dataLayer with flattened properties', () => {
    (globalThis as { dataLayer?: unknown[] }).dataLayer = [];
    trackEvent('moderation.action_taken', { action_type: 'remove' });

    const dl = (globalThis as { dataLayer?: Array<Record<string, unknown>> }).dataLayer;
    expect(dl?.[0]).toMatchObject({ event: 'moderation.action_taken', action_type: 'remove' });
  });

  it('keeps event/properties as separate fields on the in-process sink leg', () => {
    trackEvent('signup.logged_in', { event: 'attacker.overwrite', method: 'sso' });
    expect(captured).toHaveLength(1);
    expect(captured[0].event).toBe('signup.logged_in');
    expect(captured[0].properties).toMatchObject({ event: 'attacker.overwrite', method: 'sso' });
  });

  it('never throws when no dataLayer is present', () => {
    expect(() => trackEvent('signup.logged_in', {})).not.toThrow();
  });
});

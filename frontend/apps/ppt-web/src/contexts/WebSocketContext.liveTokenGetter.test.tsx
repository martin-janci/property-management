/// <reference types="vitest/globals" />
/**
 * Stale-token-on-reconnect regression for {@link WebSocketProvider}.
 *
 * Distinct from `WebSocketContext.tokenRefresh.test.tsx`, which covers the
 * happy path where a silent refresh *re-renders* the provider with a new
 * `accessToken` prop and the effect keyed on that value re-arms the socket.
 *
 * This test covers the gap that re-render does NOT cover: a reconnect that
 * fires BEFORE the rotation re-render lands — the service's own exponential
 * backoff loop (an unclean close → `scheduleReconnect` → `openConnection`), or
 * a regained-connectivity resume. Those paths re-read the socket's `getToken`
 * directly, without any React render in between.
 *
 * The bug: `WebSocketService` was constructed with
 * `getToken: () => authRef.current.accessToken` — a VALUE snapshotted at the
 * last provider render. After `refreshTokenInternal` writes a rotated token to
 * storage, a backoff reconnect that beats the incidental `setUser` re-render
 * opens the socket with the stale `?`-token and is dropped by the server.
 *
 * The fix threads the LIVE getter (`auth.getToken`, AuthContext's
 * `getAccessToken`, which reads storage every call) into the service, mirroring
 * how `lib/api.ts` / `setTokenProvider` consume it. This test rotates the token
 * WITHOUT re-rendering the provider, drives a backoff reconnect, and asserts the
 * fresh socket offers the rotated bearer token.
 */

import { render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WebSocketProvider } from './WebSocketContext';

class FakeWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;

  static instances: FakeWebSocket[] = [];

  readyState = FakeWebSocket.CONNECTING;
  onopen: ((ev: unknown) => void) | null = null;
  onclose: ((ev: unknown) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: { data: string }) => void) | null = null;

  constructor(
    public url: string,
    public protocols?: string | string[]
  ) {
    FakeWebSocket.instances.push(this);
  }

  send(): void {}

  close(): void {
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.({ code: 1000, reason: '', wasClean: true });
  }

  simulateOpen(): void {
    this.readyState = FakeWebSocket.OPEN;
    this.onopen?.({});
  }

  /** Server drop (redeploy / idle cull): an UNCLEAN close drives reconnect. */
  simulateUncleanClose(): void {
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.({ code: 1006, reason: '', wasClean: false });
  }

  get bearer(): string | undefined {
    const protocols = Array.isArray(this.protocols) ? this.protocols : [];
    return protocols.find((p) => p.startsWith('bearer.'));
  }
}

let originalWebSocket: typeof globalThis.WebSocket;

beforeEach(() => {
  vi.useFakeTimers();
  originalWebSocket = globalThis.WebSocket;
  // biome-ignore lint/suspicious/noExplicitAny: test double for the global WebSocket
  globalThis.WebSocket = FakeWebSocket as any;
  FakeWebSocket.instances = [];
});

afterEach(() => {
  globalThis.WebSocket = originalWebSocket;
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('WebSocketProvider — reconnect reads the live token getter', () => {
  it('opens the reconnect socket with the rotated token even without a re-render', () => {
    // `currentToken` stands in for the value AuthContext's `getAccessToken`
    // reads from storage. The provider never re-renders in this test — the
    // only token source that can change is this live getter.
    let currentToken = 'tok-A';
    const getToken = () => currentToken;

    render(
      <WebSocketProvider
        auth={{ accessToken: 'tok-A', isAuthenticated: true, getToken }}
        wsUrl="ws://localhost:8080"
      >
        <div>child</div>
      </WebSocketProvider>
    );

    expect(FakeWebSocket.instances).toHaveLength(1);
    const first = FakeWebSocket.instances[0];
    first.simulateOpen();
    expect(first.bearer).toBe('bearer.tok-A');

    // Silent rotation writes the new token to storage. The provider has NOT
    // re-rendered yet (the `accessToken` prop is still tok-A), so only the live
    // getter reflects the change.
    currentToken = 'tok-B';

    // The live socket drops uncleanly; the service schedules a backoff
    // reconnect. Fire the pending backoff timer to run the reconnect.
    first.simulateUncleanClose();
    vi.runOnlyPendingTimers();

    // The reconnect must have re-read the LIVE token, not the tok-A snapshot.
    const latest = FakeWebSocket.instances[FakeWebSocket.instances.length - 1];
    expect(FakeWebSocket.instances.length).toBeGreaterThanOrEqual(2);
    expect(latest.bearer).toBe('bearer.tok-B');
  });
});

import AsyncStorage from '@react-native-async-storage/async-storage';
import NetInfo, { type NetInfoState } from '@react-native-community/netinfo';
import * as SecureStore from 'expo-secure-store';
import { useCallback, useEffect, useRef, useState } from 'react';
import { getApiBaseUrl } from '../config/api';
import { CACHE_PREFIX, LAST_SYNC_KEY, QUEUE_KEY } from '../services/localCacheKeys';
import { resolveTenantId } from '../utils/session';

// Storage keys. The AsyncStorage cache/queue namespaces live in
// `services/localCacheKeys` (shared with `resetLocalData`, issue #2399). The
// access token is a SecureStore key, not part of that purgeable namespace, so
// it stays local here.
const ACCESS_TOKEN_KEY = 'ppt_access_token';

/**
 * 4xx statuses that are RECOVERABLE and must NOT drop the queued action.
 *
 * Not every 4xx is a permanent client error — some clear on their own or after
 * the client refreshes state, so replaying later can succeed:
 *   - 401 Unauthorized — the access token expired between enqueue and replay.
 *     The action is kept; `executeQueuedAction` reads the token fresh from
 *     SecureStore on every dispatch, so once AuthContext refreshes it the next
 *     reconnect replays with a valid bearer token. Dropping here silently loses
 *     offline-created content the moment a token ages out.
 *   - 408 Request Timeout — the server timed out reading the request; a retry
 *     may well complete.
 *   - 429 Too Many Requests — rate-limited; the action is throttled, not
 *     rejected. Retrying after backoff is exactly the intended behaviour.
 *
 * Everything else in the 4xx range (400/403/404/409/422/…) is treated as a
 * genuinely permanent client error and dropped, so the queue never blocks
 * forever on a request that can never win.
 */
const RETRYABLE_HTTP_STATUSES: ReadonlySet<number> = new Set([401, 408, 429]);

/**
 * Is this HTTP status a PERMANENT client error — a 4xx that can never succeed
 * on replay (400/403/404/409/422/…), as opposed to the recoverable 4xx in
 * `RETRYABLE_HTTP_STATUSES` (401/408/429) or a transient 5xx/network failure?
 *
 * Single source of truth for the drop-vs-retry decision, shared by the queue's
 * `executeQueuedAction` (drop a permanently-rejected replay) and by
 * `ReportFaultScreen` (surface a permanent 4xx as a failure at submit time
 * instead of queuing it and showing a false "saved" confirmation —
 * code-review-mobile-rn-reportfault-perm-4xx-false-saved).
 */
export function isPermanentClientError(status: number): boolean {
  return status >= 400 && status < 500 && !RETRYABLE_HTTP_STATUSES.has(status);
}

export interface CacheOptions {
  expiresIn?: number; // milliseconds
  key: string;
}

export type SyncItemStatus = 'pending' | 'syncing' | 'synced' | 'failed';

export interface QueuedAction {
  id: string;
  type: 'CREATE' | 'UPDATE' | 'DELETE';
  endpoint: string;
  method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
  body?: unknown;
  timestamp: number;
  retries: number;
  syncStatus?: SyncItemStatus;
  /**
   * Offline-edit linkage (issue #1767).
   *
   * On a CREATE this carries the temporary client-side id the entity was given
   * while offline (e.g. a fault the user reported before reconnecting). The
   * entity has no server id until the CREATE flushes, so any UPDATE/DELETE the
   * user queues against that same entity references the temp id instead.
   *
   * - On a CREATE: the temp id this action will materialise into a real id.
   * - On a dependent UPDATE/DELETE: the temp id it targets. After the CREATE
   *   replays and the server returns the real id, `processQueue` rewrites this
   *   action's `endpoint`/`body` occurrences of the temp id to the server id so
   *   the replayed edit hits the right resource.
   */
  localId?: string;
}

/**
 * Pull a server-assigned id out of a CREATE response (issue #1767).
 *
 * The api-server create endpoints return the new resource id under `id`
 * (e.g. `POST /api/v1/faults` → `{ id, message }`). Kept lenient — anything
 * non-string yields null, so an unexpected body simply skips id linkage rather
 * than corrupting a queued edit.
 */
function extractServerId(response: Record<string, unknown>): string | null {
  const id = response.id;
  return typeof id === 'string' && id.length > 0 ? id : null;
}

/**
 * Rewrite a queued action's references to a temp id with the real server id
 * (issue #1767, offline-edit linkage).
 *
 * A UPDATE/DELETE that was queued against an offline-created entity targets the
 * temp id in two places:
 *   - its `endpoint` path segment (e.g. `/api/v1/faults/<tempId>`), and
 *   - optionally its `localId` marker and any id field in its JSON `body`.
 * Once the CREATE flushes and we learn the real id, replace every occurrence so
 * the replayed edit hits the right resource. Mutates `action` in place.
 */
function remapActionIds(action: QueuedAction, mapping: Map<string, string>): void {
  if (mapping.size === 0) return;

  // The temp id this action targets, if recorded explicitly.
  const serverId = action.localId ? mapping.get(action.localId) : undefined;

  // Serialize the body once so we can do a single string replace pass over both
  // string and object bodies. Objects are round-tripped through JSON; a body
  // that isn't JSON-serializable is left untouched.
  let bodyJson: string | null = null;
  if (typeof action.body === 'string') {
    bodyJson = action.body;
  } else if (action.body !== undefined && action.body !== null) {
    try {
      bodyJson = JSON.stringify(action.body);
    } catch {
      bodyJson = null;
    }
  }
  const bodyWasObject = bodyJson !== null && typeof action.body !== 'string';

  for (const [tempId, realId] of mapping) {
    if (action.endpoint.includes(tempId)) {
      action.endpoint = action.endpoint.split(tempId).join(realId);
    }
    if (bodyJson?.includes(tempId)) {
      bodyJson = bodyJson.split(tempId).join(realId);
    }
  }

  if (bodyJson !== null) {
    if (bodyWasObject) {
      try {
        action.body = JSON.parse(bodyJson);
      } catch {
        // leave the original object body in place if it somehow won't reparse
      }
    } else {
      action.body = bodyJson;
    }
  }

  // Once linked, clear the marker so a later cycle does not try to remap again
  // against a temp id that no longer exists in the mapping.
  if (serverId) {
    action.localId = undefined;
  }
}

/**
 * Does this queued action target any of the given temp ids? (cascade-drop of
 * dependents whose parent CREATE was permanently rejected — see `processQueue`.)
 *
 * Mirrors `remapActionIds`' reference model exactly: a dependent UPDATE/DELETE
 * points at a temp id through its explicit `localId` marker, its `endpoint`
 * path segment, or an id embedded in its JSON `body`. Returns false fast for
 * the common empty-set case so it costs nothing when no CREATE was dropped.
 */
function actionReferencesTempId(action: QueuedAction, tempIds: ReadonlySet<string>): boolean {
  if (tempIds.size === 0) return false;
  if (action.localId && tempIds.has(action.localId)) return true;

  let bodyJson: string | null = null;
  if (typeof action.body === 'string') {
    bodyJson = action.body;
  } else if (action.body !== undefined && action.body !== null) {
    try {
      bodyJson = JSON.stringify(action.body);
    } catch {
      bodyJson = null;
    }
  }

  for (const tempId of tempIds) {
    if (action.endpoint.includes(tempId)) return true;
    if (bodyJson?.includes(tempId)) return true;
  }
  return false;
}

export interface SyncProgress {
  total: number;
  current: number;
  failed: number;
  /**
   * Actions still awaiting a successful (or terminal) outcome. Zero only when
   * the queue is fully drained; > 0 whenever the cycle halted early on a
   * head-of-line-blocking retryable failure with work still carried forward
   * (issue #2637).
   */
  pending: number;
  /**
   * True only when the queue was **fully drained** this cycle (`pending === 0`).
   * A cycle that halts early on a retryable head-of-line failure reports
   * `isComplete: false` with `pending > 0` — it did NOT finish (issue #2637).
   */
  isComplete: boolean;
}

export type SyncProgressCallback = (progress: SyncProgress) => void;

export interface OfflineState {
  isConnected: boolean;
  isInternetReachable: boolean | null;
  connectionType: string | null;
  queuedActionsCount: number;
  lastSyncTime: Date | null;
}

/**
 * Actions dropped this session because the server rejected them with a
 * PERMANENT client error (a 4xx not in `RETRYABLE_HTTP_STATUSES`).
 *
 * A permanent 4xx means the queued request can never win on retry (bad
 * payload, gone, forbidden, …), so `processQueue` removes it from the queue.
 * Previously that drop was silent — only a `console.error` — so offline-created
 * content the user cared about (e.g. a fault reported while offline) could
 * vanish with no user-visible signal. These dropped actions are now surfaced as
 * hook state so the UI can raise a user-visible error, regardless of which
 * caller triggered the flush (the NetInfo auto-sync listener passes no
 * callback, so callback-only reporting would miss the most common path). The
 * consumer acknowledges them via `clearPermanentFailures` once shown.
 */
export type PermanentFailure = QueuedAction;

export interface UseOfflineSupportReturn extends OfflineState {
  // Caching
  cacheData: <T>(key: string, data: T, expiresIn?: number) => Promise<void>;
  getCachedData: <T>(key: string) => Promise<T | null>;
  clearCache: (key?: string) => Promise<void>;
  // Offline queue
  addToQueue: (action: Omit<QueuedAction, 'id' | 'timestamp' | 'retries'>) => Promise<void>;
  getQueuedActions: () => Promise<QueuedAction[]>;
  processQueue: (onProgress?: SyncProgressCallback) => Promise<{ success: number; failed: number }>;
  clearQueue: () => Promise<void>;
  // Sync
  syncData: (onProgress?: SyncProgressCallback) => Promise<void>;
  isSyncing: boolean;
  // Sync progress (for UI binding)
  syncProgress: SyncProgress | null;
  /**
   * Actions dropped this session on a permanent 4xx (see `PermanentFailure`).
   * The UI watches this to surface a user-visible error instead of the item
   * disappearing silently, then calls `clearPermanentFailures` to acknowledge.
   */
  permanentFailures: PermanentFailure[];
  /** Acknowledge and clear the surfaced permanent-failure list. */
  clearPermanentFailures: () => void;
}

export function useOfflineSupport(): UseOfflineSupportReturn {
  const [isConnected, setIsConnected] = useState(true);
  const [isInternetReachable, setIsInternetReachable] = useState<boolean | null>(null);
  const [connectionType, setConnectionType] = useState<string | null>(null);
  const [queuedActionsCount, setQueuedActionsCount] = useState(0);
  const [lastSyncTime, setLastSyncTime] = useState<Date | null>(null);
  const [isSyncing, setIsSyncing] = useState(false);
  const [syncProgress, setSyncProgress] = useState<SyncProgress | null>(null);
  // Permanent 4xx drops surfaced for the UI (issue: silent permanent-4xx drop).
  const [permanentFailures, setPermanentFailures] = useState<PermanentFailure[]>([]);

  // Synchronous re-entrancy guard for processQueue (issue #1767).
  //
  // processQueue is invoked from two places that can overlap: the
  // NetInfo.addEventListener callback (on every connectivity flip) and
  // syncData. The `isSyncing` React state is stale inside the long-lived
  // NetInfo closure (it captures the value from the render that registered
  // the listener), so it cannot guard against a concurrent run. A ref is read
  // synchronously and always current, so it is the real lock: set true at
  // entry, cleared in `finally`. Without it, two overlapping flushes each read
  // the same queue and double-dispatch every action.
  const syncingRef = useRef(false);

  // Serialization lock for persisted-queue read-modify-write operations
  // (silent concurrent-enqueue data loss).
  //
  // `addToQueue` reads the queue, pushes one action, then writes it back —
  // and the read and the write straddle `await` boundaries. Two enqueues
  // fired in the same tick (a screen that queues two mutations at once, two
  // screens, rapid taps) therefore both read the SAME snapshot before either
  // writes, and the second write clobbers the first: one queued offline edit
  // vanishes with no error. JS being single-threaded does not help — the loss
  // window is exactly the await between read and write.
  //
  // Every mutating queue operation chains through this ref so their
  // read-modify-write sections run strictly one-at-a-time. `processQueue`
  // already re-reads and merges under its own `syncingRef` guard (issue
  // #1767), so it does not go through this lock; this lock closes the
  // remaining enqueue-vs-enqueue (and enqueue-vs-clear) window.
  const queueWriteLock = useRef<Promise<unknown>>(Promise.resolve());

  const runExclusive = useCallback(<T>(fn: () => Promise<T>): Promise<T> => {
    // Chain onto the tail of the lock regardless of whether the previous
    // holder resolved or rejected, so one failed enqueue never wedges the
    // queue for every later one.
    const run = queueWriteLock.current.then(fn, fn);
    queueWriteLock.current = run.then(
      () => undefined,
      () => undefined
    );
    return run;
  }, []);

  // Get all queued actions
  const getQueuedActions = useCallback(async (): Promise<QueuedAction[]> => {
    try {
      const queue = await AsyncStorage.getItem(QUEUE_KEY);
      return queue ? JSON.parse(queue) : [];
    } catch (error) {
      console.error('Failed to get queued actions:', error);
      return [];
    }
  }, []);

  const loadLastSyncTime = useCallback(async () => {
    try {
      const timestamp = await AsyncStorage.getItem(LAST_SYNC_KEY);
      if (timestamp) {
        setLastSyncTime(new Date(Number.parseInt(timestamp, 10)));
      }
    } catch (error) {
      console.error('Failed to load last sync time:', error);
    }
  }, []);

  const loadQueueCount = useCallback(async () => {
    try {
      const queue = await getQueuedActions();
      setQueuedActionsCount(queue.length);
    } catch (error) {
      console.error('Failed to load queue count:', error);
    }
  }, [getQueuedActions]);

  // Execute a single queued action against the real backend.
  //
  // The queue stores `endpoint` as either an absolute URL or a path
  // beginning with `/`. For relative paths we prefix the configured API
  // base URL. The bearer token (if available) is read from SecureStore
  // at dispatch time so token rotations between enqueue and replay are
  // honored.
  const executeQueuedAction = useCallback(
    async (action: QueuedAction): Promise<Record<string, unknown> | null> => {
      const url = action.endpoint.startsWith('http')
        ? action.endpoint
        : `${getApiBaseUrl()}${action.endpoint}`;

      const accessToken = await SecureStore.getItemAsync(ACCESS_TOKEN_KEY);
      const headers: Record<string, string> = {
        'Content-Type': 'application/json',
      };
      if (accessToken) {
        headers.Authorization = `Bearer ${accessToken}`;
        // Tenant-scoped api-server routes (RlsConnection extractor on
        // /faults, /voting, /buildings, …) reject requests without
        // X-Tenant-ID. The tenant id lives in the JWT's `tenant_id`
        // claim — extract it so replayed offline actions hit the same
        // tenant the user was signed into when they enqueued.
        const tenantId = await resolveTenantId(accessToken);
        if (tenantId) {
          headers['X-Tenant-ID'] = tenantId;
        }
      }

      const response = await fetch(url, {
        method: action.method,
        headers,
        body: action.body !== undefined ? JSON.stringify(action.body) : undefined,
      });

      if (!response.ok) {
        // Classify the failure so processQueue can decide to DROP vs RETRY.
        // Most 4xx are permanent (the request will never succeed on retry —
        // bad payload, gone, forbidden, …) so the action is dropped without
        // burning reconnects on a hopeless replay. But the recoverable
        // statuses in RETRYABLE_HTTP_STATUSES (401 expired-token / 408 timeout
        // / 429 rate-limit) are transient: dropping them silently loses
        // offline-created content, so they are left UNMARKED and flow through
        // the same carry-forward path as 5xx / network failures — kept in the
        // queue and re-attempted (401 replays with a refreshed token) until
        // they succeed or turn permanent.
        const error = new Error(`HTTP ${response.status} on ${action.method} ${action.endpoint}`);
        if (isPermanentClientError(response.status)) {
          // Mark the error so processQueue drops it instead of retrying.
          (error as Error & { permanent?: boolean }).permanent = true;
        }
        throw error;
      }

      // Parse and return the response body so the caller can read a CREATE's
      // server-assigned id (issue #1767: offline-edit linkage remaps a queued
      // UPDATE/DELETE's temp id onto this id). 204 / empty / non-JSON bodies
      // return null — there is nothing to link against.
      if (response.status === 204) {
        return null;
      }
      try {
        return (await response.json()) as Record<string, unknown>;
      } catch {
        return null;
      }
    },
    []
  );

  // Process offline queue when back online
  const processQueue = useCallback(
    async (onProgress?: SyncProgressCallback): Promise<{ success: number; failed: number }> => {
      if (!isConnected || !isInternetReachable) {
        return { success: 0, failed: 0 };
      }

      // Re-entrancy guard (issue #1767): bail if a flush is already running so
      // the NetInfo-listener call and a syncData call can never overlap and
      // double-dispatch the same actions. Checked + set synchronously before
      // any await so there is no interleaving window.
      if (syncingRef.current) {
        return { success: 0, failed: 0 };
      }
      syncingRef.current = true;

      setIsSyncing(true);
      let success = 0;
      let failed = 0;

      try {
        const queue = await getQueuedActions();
        const total = queue.length;

        if (total === 0) {
          return { success: 0, failed: 0 };
        }

        // Snapshot the ids present when the flush started. Anything in the
        // queue afterwards that is NOT in this set was enqueued *during* the
        // flush and must be preserved verbatim (issue #1767 — the old code
        // overwrote the whole queue and clobbered those).
        const flushStartIds = new Set(queue.map((a) => a.id));

        // Initialize progress
        const initialProgress: SyncProgress = {
          total,
          current: 0,
          failed: 0,
          pending: total,
          isComplete: false,
        };
        setSyncProgress(initialProgress);
        onProgress?.(initialProgress);

        // Did the cycle stop early on a retryable head-of-line failure? If so
        // the queue is NOT drained and the final progress must reflect that
        // (issue #2637). `haltedAt` records how far we got so the final
        // `current` is accurate.
        let halted = false;
        let haltedAt = total;

        // Classify every action in the ORIGINAL queue order so we can rebuild
        // the carry-forward list as a strict-FIFO subsequence (issue #1767):
        //   - `succeededIds`: flushed OK (or terminally failed) → drop.
        //   - terminal failures (permanent 4xx or retries exhausted) → drop.
        //   - everything else → keep, in original order, so a later UPDATE can
        //     never overtake an earlier CREATE it depends on.
        const succeededIds = new Set<string>();
        const terminalFailureIds = new Set<string>();

        // Actions dropped this cycle on a PERMANENT 4xx. Collected so the drop
        // can be surfaced to the user instead of vanishing with only a
        // console.error (issue: silent permanent-4xx drop). Appended to the
        // hook's `permanentFailures` state after the loop, so every caller —
        // including the NetInfo auto-sync listener that passes no callback —
        // gets user-visible feedback.
        const droppedPermanent: QueuedAction[] = [];

        // Offline-edit linkage (issue #1767): when a CREATE that carries a temp
        // `localId` flushes and the server returns the real id, record the
        // mapping so subsequent queued actions targeting that temp id can be
        // rewritten before they are dispatched.
        const tempIdToServerId = new Map<string, string>();

        // Temp ids of CREATEs PERMANENTLY rejected (4xx) this cycle. The entity
        // will never exist server-side, so any queued UPDATE/DELETE targeting
        // one of these is doomed — it is cascade-dropped (and surfaced) WITHOUT
        // firing a request that could only 404 (mobile-offline-4xx-drop).
        // Contrast `tempIdToServerId`, which records the SUCCESS case.
        const droppedCreateTempIds = new Set<string>();

        for (let i = 0; i < queue.length; i++) {
          const action = queue[i];

          // Apply any known temp→server id remap to this action before sending
          // it, so a dependent UPDATE/DELETE hits the freshly created resource
          // rather than the stale temp id.
          remapActionIds(action, tempIdToServerId);

          // Cascade-drop a dependent edit whose parent CREATE was PERMANENTLY
          // rejected (4xx) earlier this cycle: the target entity will never
          // exist server-side, so dispatching would only 404. Drop + surface it
          // directly instead of burning a doomed request, then keep draining —
          // permanent drops never halt the cycle (mobile-offline-4xx-drop).
          if (actionReferencesTempId(action, droppedCreateTempIds)) {
            action.retries++;
            failed++;
            terminalFailureIds.add(action.id);
            droppedPermanent.push(action);
            // Keep the cascade transitive: a chained CREATE that itself targeted
            // a dropped temp id can never materialise either, so its own temp id
            // must also doom its dependents.
            if (action.localId) {
              droppedCreateTempIds.add(action.localId);
            }
            console.error('Action dropped — parent CREATE permanently failed (4xx):', action);
            const cascadeProgress: SyncProgress = {
              total,
              current: i + 1,
              failed,
              pending: total - success - failed,
              isComplete: false,
            };
            setSyncProgress(cascadeProgress);
            onProgress?.(cascadeProgress);
            continue;
          }

          try {
            const result = await executeQueuedAction(action);
            success++;
            succeededIds.add(action.id);

            // If this CREATE represented a temp id and the server handed back a
            // real one, remember the mapping for the rest of the loop.
            if (action.localId && result) {
              const serverId = extractServerId(result);
              if (serverId) {
                tempIdToServerId.set(action.localId, serverId);
              }
            }
          } catch (error) {
            // Distinguish TERMINAL from TRANSIENT outcomes:
            //   - TERMINAL (4xx): executeQueuedAction marks the error
            //     `permanent`. Replaying will never succeed (bad payload, gone,
            //     forbidden, …), so the action is dropped — keeping it would
            //     block the queue forever on a request that can't win.
            //   - TRANSIENT (5xx / network): the server or link is temporarily
            //     unavailable. These are NEVER dropped, no matter how many times
            //     they have been retried — dropping them silently loses
            //     offline-created content (a fault the user reported offline,
            //     etc.). They are carried forward and re-attempted every
            //     reconnect until they succeed or turn terminal.
            const isPermanent = (error as { permanent?: boolean })?.permanent === true;
            // `retries` is still bumped for observability / UI (and so an
            // exponential-backoff scheduler could read it later), but it no
            // longer gates dropping a transient action — that was the data-loss
            // bug: a 5xx that persisted across 3 reconnects silently discarded
            // the queued item.
            action.retries++;
            if (isPermanent) {
              failed++;
              terminalFailureIds.add(action.id);
              // Record the dropped action so the UI can raise a user-visible
              // error — the drop used to be silent (console.error only), so an
              // offline-created item rejected by the server just disappeared.
              droppedPermanent.push(action);
              // If a CREATE carrying a temp id is permanently rejected its
              // entity will never exist — record the temp id so dependent edits
              // queued against it are cascade-dropped above instead of each
              // firing a doomed request that can only 404 (mobile-offline-4xx-drop).
              if (action.localId) {
                droppedCreateTempIds.add(action.localId);
              }
              console.error('Action permanently failed (4xx), dropping:', action);
              // A terminal failure can't block its successors — skip it and keep
              // draining the rest of the queue this cycle.
            } else {
              // Strict-FIFO head-of-line blocking (issue #1767): a *transient*
              // failure halts the cycle. The failed action and every action
              // after it are carried forward in their original order, so a later
              // UPDATE can never be dispatched ahead of an earlier CREATE that
              // is still being retried (which would hit a resource that doesn't
              // exist server-side yet). They retry next reconnect, in order.
              // Flag it so the UI can surface "waiting to sync" without implying
              // the item was lost.
              action.syncStatus = 'failed';
              // Record the head-of-line halt so the final progress reports the
              // queue as NOT drained, with the carried-forward pending count
              // (issue #2637).
              halted = true;
              haltedAt = i + 1;
              const haltedProgress: SyncProgress = {
                total,
                current: i + 1,
                failed,
                // Everything from the failed action onward is still queued.
                pending: total - success - failed,
                isComplete: false,
              };
              setSyncProgress(haltedProgress);
              onProgress?.(haltedProgress);
              break;
            }
          }

          // Update progress after each item
          const currentProgress: SyncProgress = {
            total,
            current: i + 1,
            failed,
            pending: total - success - failed,
            isComplete: false,
          };
          setSyncProgress(currentProgress);
          onProgress?.(currentProgress);
        }

        // Re-read the queue so we pick up anything enqueued during the flush,
        // then persist atomically by merge rather than overwrite (issue #1767):
        //   newlyEnqueued = actions whose id was NOT present at flush start
        //   carriedForward = original actions that neither succeeded nor
        //                    terminally failed, in their ORIGINAL order (FIFO)
        // Order: carried-forward retries first (they were enqueued earliest),
        // then the during-flush arrivals, preserving overall FIFO.
        const latest = await getQueuedActions();
        const byId = new Map(queue.map((a) => [a.id, a] as const));
        // Carry forward everything that neither succeeded nor terminally failed
        // — EXCEPT dependents of a CREATE permanently dropped this cycle. If the
        // loop halted on a transient failure before reaching such a dependent it
        // would otherwise be persisted still pointing at a temp id the server
        // will never know, only to 404 next cycle. Drop + surface it now
        // instead, so the cascade holds even across a mid-cycle halt
        // (mobile-offline-4xx-drop).
        const carriedForward: QueuedAction[] = [];
        for (const a of queue) {
          if (succeededIds.has(a.id) || terminalFailureIds.has(a.id)) continue;
          if (actionReferencesTempId(a, droppedCreateTempIds)) {
            failed++;
            droppedPermanent.push(a);
            continue;
          }
          carriedForward.push(a);
        }
        const newlyEnqueued: QueuedAction[] = [];
        for (const a of latest) {
          if (flushStartIds.has(a.id)) continue;
          // A during-flush arrival may itself reference a temp id that was
          // resolved in this run (e.g. an edit queued right after the create);
          // apply the remap so its replay next cycle targets the server id.
          remapActionIds(a, tempIdToServerId);
          // …or it may target a CREATE that was just permanently dropped, in
          // which case it is equally doomed — cascade-drop + surface it too.
          if (actionReferencesTempId(a, droppedCreateTempIds)) {
            failed++;
            droppedPermanent.push(a);
            continue;
          }
          newlyEnqueued.push(a);
        }
        // Prefer the original (post-retry-increment) objects for carried items
        // so their bumped `retries` count is what gets persisted. Also apply the
        // temp→server id remap before persisting: a cycle that halts on a
        // head-of-line failure breaks the loop before reaching dependent
        // UPDATE/DELETEs queued *after* the halt point, so those never got
        // remapped in-loop. `tempIdToServerId` is in-memory only and is gone
        // next cycle, so if a CREATE already resolved its temp id this cycle we
        // must rewrite its dependents now or the mapping is lost and the edit
        // orphans onto a temp id that no longer exists server-side (same reason
        // `newlyEnqueued` is remapped above). remapActionIds is a no-op for
        // actions that carry no still-live temp id, so re-applying it to items
        // that were already remapped in-loop is safe.
        const merged = [
          ...carriedForward.map((a) => {
            const carried = byId.get(a.id) ?? a;
            remapActionIds(carried, tempIdToServerId);
            return carried;
          }),
          ...newlyEnqueued,
        ];

        await AsyncStorage.setItem(QUEUE_KEY, JSON.stringify(merged));
        setQueuedActionsCount(merged.length);

        // Update last sync time
        const now = Date.now();
        await AsyncStorage.setItem(LAST_SYNC_KEY, now.toString());
        setLastSyncTime(new Date(now));

        // Final progress update. `isComplete` reflects whether the queue was
        // actually drained — NOT merely that the cycle ended (issue #2637). A
        // cycle that halted early on a retryable head-of-line failure leaves
        // `merged` non-empty, so it must report `isComplete: false` with the
        // carried-forward `pending` count rather than falsely claiming success.
        const pending = merged.length;
        const finalProgress: SyncProgress = {
          total,
          current: halted ? haltedAt : total,
          failed,
          pending,
          isComplete: pending === 0,
        };
        setSyncProgress(finalProgress);
        onProgress?.(finalProgress);

        // Surface any permanent 4xx drops so the UI can show a user-visible
        // error. Appended (not replaced) so drops from a previous cycle the
        // user hasn't acknowledged yet are not lost.
        if (droppedPermanent.length > 0) {
          setPermanentFailures((prev) => [...prev, ...droppedPermanent]);
        }

        return { success, failed };
      } catch (error) {
        console.error('Failed to process queue:', error);
        return { success, failed };
      } finally {
        syncingRef.current = false;
        setIsSyncing(false);
      }
    },
    [isConnected, isInternetReachable, getQueuedActions, executeQueuedAction]
  );

  // Monitor network status
  useEffect(() => {
    const unsubscribe = NetInfo.addEventListener((state: NetInfoState) => {
      setIsConnected(state.isConnected ?? false);
      setIsInternetReachable(state.isInternetReachable);
      setConnectionType(state.type);

      // Auto-sync when coming back online
      if (state.isConnected && state.isInternetReachable) {
        processQueue();
      }
    });

    // Initial network check
    NetInfo.fetch().then((state: NetInfoState) => {
      setIsConnected(state.isConnected ?? false);
      setIsInternetReachable(state.isInternetReachable);
      setConnectionType(state.type);
    });

    // Load last sync time
    loadLastSyncTime();

    // Load queue count
    loadQueueCount();

    return () => unsubscribe();
  }, [processQueue, loadLastSyncTime, loadQueueCount]);

  // Cache data locally
  const cacheData = useCallback(
    async <T>(key: string, data: T, expiresIn?: number): Promise<void> => {
      try {
        const cacheEntry = {
          data,
          timestamp: Date.now(),
          expiresAt: expiresIn ? Date.now() + expiresIn : null,
        };
        await AsyncStorage.setItem(`${CACHE_PREFIX}${key}`, JSON.stringify(cacheEntry));
      } catch (error) {
        console.error('Failed to cache data:', error);
      }
    },
    []
  );

  // Get cached data
  const getCachedData = useCallback(async <T>(key: string): Promise<T | null> => {
    try {
      const cached = await AsyncStorage.getItem(`${CACHE_PREFIX}${key}`);
      if (!cached) return null;

      const { data, expiresAt } = JSON.parse(cached);

      // Check if expired
      if (expiresAt && Date.now() > expiresAt) {
        await AsyncStorage.removeItem(`${CACHE_PREFIX}${key}`);
        return null;
      }

      return data as T;
    } catch (error) {
      console.error('Failed to get cached data:', error);
      return null;
    }
  }, []);

  // Clear cache
  const clearCache = useCallback(async (key?: string): Promise<void> => {
    try {
      if (key) {
        await AsyncStorage.removeItem(`${CACHE_PREFIX}${key}`);
      } else {
        // Clear all cache entries
        const keys = await AsyncStorage.getAllKeys();
        const cacheKeys = keys.filter((k: string) => k.startsWith(CACHE_PREFIX));
        await AsyncStorage.removeMany(cacheKeys);
      }
    } catch (error) {
      console.error('Failed to clear cache:', error);
    }
  }, []);

  // Add action to offline queue
  const addToQueue = useCallback(
    async (action: Omit<QueuedAction, 'id' | 'timestamp' | 'retries'>): Promise<void> => {
      // A persistence failure here is NOT swallowed — it propagates to the
      // awaiting caller. addToQueue is how the offline/sync queue accepts
      // offline-created content (a fault reported or a meter reading taken
      // while offline); if the AsyncStorage write fails (device storage full /
      // quota exceeded) the action was never persisted, so resolving normally
      // would report a false success and lose the content with no user signal.
      // The screens that enqueue (ReportFaultScreen / MeterReadingScreen)
      // already `await addToQueue` inside a try/catch and surface a user-facing
      // alert on rejection; the old `catch → console.error → resolve` path
      // swallowed the failure and made that handling unreachable
      // (code-review-mobile-rn-queue-swallow-error).
      //
      // Serialize the whole read-modify-write through the queue lock so two
      // concurrent enqueues can't both read the same snapshot and have the
      // later write clobber the earlier one (silent offline data loss). The
      // id/timestamp are generated inside the critical section so a retried
      // waiter still gets a fresh, unique id. runExclusive releases the lock on
      // rejection too, so a failed enqueue never wedges later ones.
      await runExclusive(async () => {
        const newAction: QueuedAction = {
          ...action,
          id: `${Date.now()}-${Math.random().toString(36).substring(2)}`,
          timestamp: Date.now(),
          retries: 0,
        };

        // Re-read the queue immediately before writing so an enqueue that
        // races a concurrent flush appends to the freshest queue rather than
        // to a stale snapshot read earlier (issue #1767). Combined with
        // processQueue merging by id, this keeps a fault enqueued mid-flush
        // from being lost.
        const queue = await getQueuedActions();
        queue.push(newAction);
        await AsyncStorage.setItem(QUEUE_KEY, JSON.stringify(queue));
        setQueuedActionsCount(queue.length);
      });
    },
    [getQueuedActions, runExclusive]
  );

  // Acknowledge and clear the surfaced permanent-failure list. Called by the UI
  // once it has shown the user the "some offline changes were discarded" error.
  const clearPermanentFailures = useCallback((): void => {
    setPermanentFailures([]);
  }, []);

  // Clear the offline queue
  const clearQueue = useCallback(async (): Promise<void> => {
    try {
      // Through the same lock as addToQueue so a clear can't interleave with an
      // in-flight enqueue's read-modify-write (which would otherwise resurrect
      // cleared items or drop the just-enqueued one).
      await runExclusive(async () => {
        await AsyncStorage.removeItem(QUEUE_KEY);
        setQueuedActionsCount(0);
      });
    } catch (error) {
      console.error('Failed to clear queue:', error);
    }
  }, [runExclusive]);

  // Sync all data
  const syncData = useCallback(
    async (onProgress?: SyncProgressCallback): Promise<void> => {
      if (!isConnected || !isInternetReachable) {
        return;
      }

      setIsSyncing(true);

      try {
        // Process offline queue first. Per-domain prefetching (announcements,
        // faults, votes) is intentionally left to each screen's own
        // useQuery + cacheData call so this hook stays endpoint-agnostic.
        await processQueue(onProgress);
      } catch (error) {
        console.error('Failed to sync data:', error);
      } finally {
        setIsSyncing(false);
      }
    },
    [isConnected, isInternetReachable, processQueue]
  );

  return {
    isConnected,
    isInternetReachable,
    connectionType,
    queuedActionsCount,
    lastSyncTime,
    cacheData,
    getCachedData,
    clearCache,
    addToQueue,
    getQueuedActions,
    processQueue,
    clearQueue,
    syncData,
    isSyncing,
    syncProgress,
    permanentFailures,
    clearPermanentFailures,
  };
}

/**
 * Regression test for `WidgetBridge.configureWidget` native-registration
 * rollback.
 *
 * Context: churn hot spot `churn-mobile-widgets-widgetbridge`, correlating with
 * the open `code-review-mobile-rn-widgets-*` orphan-cleanup items.
 *
 * `configureWidget` persists the JS config up front, then (if the native module
 * is present) `registerForUpdates` followed by `refreshWidget`. Its catch block
 * rolls back the *persisted config* so a failed setup leaves no JS orphan. But
 * `registerForUpdates` can succeed and a later step (`refreshWidget`, or the
 * `cacheWidgetData` already behind it on a retry) can throw — in which case the
 * native side is left registered for background updates while the JS config is
 * removed. That is exactly the inverse orphan `removeWidget`'s own doc-comment
 * warns about: "a widget still registered for background updates natively with
 * no JS config to render from, which no code path can ever clean up".
 *
 * The fix unregisters the native background-update registration during rollback
 * when the widget was brand new (no prior config to fall back to), so a failed
 * `configureWidget` leaves neither a JS orphan nor a native orphan.
 *
 * `WidgetBridge` captures `NativeModules.PPTWidget` at module-load time, so the
 * native mock is installed before the module is (re-)required via
 * `jest.isolateModules`. AsyncStorage's jest mock is backed by an in-memory
 * store so `getAllWidgetConfigs` / `saveWidgetConfig` / `removeWidgetConfig`
 * behave like real device storage.
 */
import AsyncStorage from '@react-native-async-storage/async-storage';

import { WIDGET_CONFIG_KEY } from '../services/localCacheKeys';
import type { WidgetConfig } from './types';
import { WidgetBridge } from './WidgetBridge';

const mockedGetItem = AsyncStorage.getItem as jest.Mock;
const mockedSetItem = AsyncStorage.setItem as jest.Mock;

const CONFIG: WidgetConfig = {
  id: 'widget-configure-rollback-native',
  type: 'notifications_count',
  size: 'small',
  refreshInterval: 15,
};

function loadBridgeWithNative(nativeMock: Record<string, jest.Mock>): WidgetBridge {
  // biome-ignore lint/suspicious/noExplicitAny: test-only native module injection
  const rn = require('react-native') as any;
  rn.NativeModules.PPTWidget = nativeMock;
  let bridge!: WidgetBridge;
  jest.isolateModules(() => {
    const { WidgetBridge: IsolatedBridge } = require('./WidgetBridge');
    bridge = new IsolatedBridge('https://api.test.invalid');
  });
  return bridge;
}

describe('WidgetBridge.configureWidget native-registration rollback', () => {
  let store: Record<string, string>;
  let originalFetch: typeof globalThis.fetch;

  beforeEach(() => {
    jest.clearAllMocks();
    store = {};
    mockedGetItem.mockImplementation(async (key: string) => store[key] ?? null);
    mockedSetItem.mockImplementation(async (key: string, value: string) => {
      store[key] = value;
    });
    originalFetch = globalThis.fetch;
    // Data fetch succeeds so the failure is isolated to the native refresh step.
    globalThis.fetch = jest.fn().mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => ({ groups: [], totalUnread: 0 }),
    }) as unknown as typeof fetch;
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    // biome-ignore lint/suspicious/noExplicitAny: test-only native module cleanup
    const rn = require('react-native') as any;
    rn.NativeModules.PPTWidget = undefined;
  });

  it('unregisters native updates when refreshWidget fails on a brand-new widget', async () => {
    const registerForUpdates = jest.fn().mockResolvedValue(undefined);
    const refreshWidget = jest.fn().mockRejectedValue(new Error('native refresh boom'));
    const unregisterFromUpdates = jest.fn().mockResolvedValue(undefined);

    const bridge = loadBridgeWithNative({
      registerForUpdates,
      refreshWidget,
      unregisterFromUpdates,
    });

    await expect(bridge.configureWidget(CONFIG)).rejects.toThrow('native refresh boom');

    // Native was registered, then the refresh blew up.
    expect(registerForUpdates).toHaveBeenCalledWith(CONFIG.id, CONFIG.refreshInterval);
    // The background-update registration must be torn down so the native side
    // isn't left tracking a widget the JS layer just rolled back.
    expect(unregisterFromUpdates).toHaveBeenCalledWith(CONFIG.id);

    // And the JS config is rolled back as before (no JS orphan either).
    expect(await bridge.getAllConfigs()).toEqual([]);
    const persisted = store[WIDGET_CONFIG_KEY];
    expect(persisted === undefined ? [] : JSON.parse(persisted)).toEqual([]);
  });

  it('does not unregister a pre-existing widget on reconfigure failure', async () => {
    // A prior config exists: on failure we restore it, and the native
    // registration still has a JS config behind it, so it must NOT be torn down.
    const priorConfig: WidgetConfig = { ...CONFIG, refreshInterval: 60 };
    store[WIDGET_CONFIG_KEY] = JSON.stringify([priorConfig]);

    const registerForUpdates = jest.fn().mockResolvedValue(undefined);
    const refreshWidget = jest.fn().mockRejectedValue(new Error('native refresh boom'));
    const unregisterFromUpdates = jest.fn().mockResolvedValue(undefined);

    const bridge = loadBridgeWithNative({
      registerForUpdates,
      refreshWidget,
      unregisterFromUpdates,
    });

    await expect(bridge.configureWidget(CONFIG)).rejects.toThrow('native refresh boom');

    // No teardown: the prior JS config is still there to render from.
    expect(unregisterFromUpdates).not.toHaveBeenCalled();
    expect(await bridge.getAllConfigs()).toEqual([priorConfig]);
  });
});

/**
 * Regression test for `WidgetBridge.updateAllWidgets` native-refresh isolation.
 *
 * Context: code-review finding
 * `code-review-mobile-rn-widgets-native-halt`. `updateAllWidgets` looped
 * `await NativeWidget.refreshWidget(...)` with no per-iteration guard, so the
 * first widget whose native refresh rejected threw out of the loop and left
 * every later widget stale — one bad payload halted the whole batch. The fix
 * isolates each native call in a try/catch (mirroring the per-widget fallback
 * in `WidgetDataProvider.updateAllWidgets`) and surfaces the error via
 * `console.warn`, so a single failure no longer aborts the rest.
 *
 * The native module `NativeModules.PPTWidget` is absent under jest-expo and the
 * bridge captures it at module load (`const NativeWidget = NativeModules.PPTWidget`).
 * So we inject a mock native module, then `jest.resetModules()` + `require` the
 * bridge fresh so it picks the mock up. `WidgetDataProvider` is mocked to return
 * a fixed set of widgets without touching storage or the network.
 */
import { NativeModules } from 'react-native';

import type { WidgetData } from './types';

const refreshWidget = jest.fn<Promise<void>, [string, string]>();

/** Three widgets' worth of fresh data for the batch refresh. */
function makeResults(): Map<string, WidgetData> {
  const base: WidgetData = {
    type: 'notifications_count',
    unreadCount: 1,
    categories: { announcements: 1, faults: 0, votes: 0, documents: 0, messages: 0 },
  };
  return new Map([
    ['w1', base],
    ['w2', base],
    ['w3', base],
  ]);
}

describe('WidgetBridge.updateAllWidgets native-refresh isolation', () => {
  let warnSpy: jest.SpyInstance;

  beforeEach(() => {
    jest.resetModules();
    refreshWidget.mockReset();
    warnSpy = jest.spyOn(console, 'warn').mockImplementation(() => undefined);

    // Inject the native module the real device provides (absent under jest-expo).
    (NativeModules as Record<string, unknown>).PPTWidget = {
      refreshWidget,
      refreshAllWidgets: jest.fn(),
      registerForUpdates: jest.fn(),
      unregisterFromUpdates: jest.fn(),
      getInstalledWidgets: jest.fn(),
      isWidgetSupported: jest.fn(),
    };

    // Stub the data provider so the bridge gets a deterministic batch without
    // hitting AsyncStorage or the network.
    jest.doMock('./WidgetDataProvider', () => ({
      WidgetDataProvider: class {
        setAuthToken(): void {}
        updateAllWidgets(): Promise<Map<string, WidgetData>> {
          return Promise.resolve(makeResults());
        }
      },
    }));
  });

  afterEach(() => {
    warnSpy.mockRestore();
    (NativeModules as Record<string, unknown>).PPTWidget = undefined;
    jest.dontMock('./WidgetDataProvider');
  });

  it('refreshes every widget even when one widget refresh rejects', async () => {
    // First widget's native refresh blows up; the rest succeed.
    refreshWidget
      .mockRejectedValueOnce(new Error('native refresh boom'))
      .mockResolvedValue(undefined);

    // Fresh require so the module-level NativeWidget binds to our mock.
    const { WidgetBridge } = require('./WidgetBridge') as typeof import('./WidgetBridge');
    const bridge = new WidgetBridge('https://api.test.invalid');

    // Must resolve (not reject) despite the first failure.
    await expect(bridge.updateAllWidgets()).resolves.toBeUndefined();

    // All three widgets were attempted — the failure did not halt the loop.
    expect(refreshWidget).toHaveBeenCalledTimes(3);
    expect(refreshWidget.mock.calls.map((c) => c[0])).toEqual(['w1', 'w2', 'w3']);

    // The per-widget error was surfaced, not swallowed.
    expect(warnSpy).toHaveBeenCalledWith(expect.stringContaining('w1'), expect.any(Error));
  });
});

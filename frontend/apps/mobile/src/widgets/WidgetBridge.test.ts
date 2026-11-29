/**
 * Characterization tests for `WidgetBridge` (Epic 49 — Home Screen Widgets).
 *
 * Context: code-review finding `code-review-mobile-rn-widgets-no-tests`.
 * `WidgetBridge` ships the home/dashboard widget bridge logic — deep-link
 * parsing/building, platform-support detection, and the widget-type catalogue —
 * but had no test coverage, while its sibling `WidgetDataProvider` did. These
 * tests pin the current, pure, deterministic behavior so future refactors of
 * the widget bridge have a safety net. They are intentionally characterization
 * tests (they assert what the code does today), not a bug fix.
 *
 * The native side (`NativeModules.PPTWidget`) is absent under jest-expo, so the
 * bridge's native calls are no-ops here and the tests exercise the JS logic
 * only. `WidgetDataProvider` is constructed with a dummy base URL and never hits
 * the network in these cases.
 */
import { Platform } from 'react-native';

import type { WidgetDeepLink, WidgetType } from './types';
import { WidgetBridge } from './WidgetBridge';

const ALL_WIDGET_TYPES: WidgetType[] = [
  'notifications_count',
  'latest_announcement',
  'pending_votes',
  'active_faults',
  'upcoming_meetings',
  'quick_actions',
];

const ALL_SIZES = new Set(['small', 'medium', 'large']);

function makeBridge(): WidgetBridge {
  return new WidgetBridge('https://api.test.invalid');
}

describe('WidgetBridge.parseWidgetDeepLink', () => {
  const bridge = makeBridge();

  it.each([
    ['ppt://dashboard', { screen: 'Dashboard', query: {} }],
    ['ppt://faults', { screen: 'Faults', faultId: undefined, query: {} }],
    ['ppt://faults/123', { screen: 'Faults', faultId: '123', query: {} }],
    ['ppt://fault/report', { screen: 'ReportFault', query: {} }],
    ['ppt://announcements/a-9', { screen: 'Announcements', announcementId: 'a-9', query: {} }],
    ['ppt://announcements', { screen: 'Announcements', announcementId: undefined, query: {} }],
    ['ppt://voting/v-7', { screen: 'Voting', voteId: 'v-7', query: {} }],
    ['ppt://voting', { screen: 'Voting', voteId: undefined, query: {} }],
    ['ppt://documents', { screen: 'Documents', query: {} }],
  ])('parses %s', (url, expected) => {
    expect(bridge.parseWidgetDeepLink(url as string)).toEqual(expected);
  });

  it('extracts query parameters', () => {
    expect(bridge.parseWidgetDeepLink('ppt://faults/5?source=widget&foo=bar')).toEqual({
      screen: 'Faults',
      faultId: '5',
      query: { source: 'widget', foo: 'bar' },
    });
  });

  it.each([
    ['wrong protocol', 'https://dashboard'],
    ['unknown route', 'ppt://unknown-route'],
    ['bare fault (not report)', 'ppt://fault'],
    ['malformed url', 'not a url'],
    ['empty string', ''],
  ])('returns null for %s', (_label, url) => {
    expect(bridge.parseWidgetDeepLink(url)).toBeNull();
  });
});

describe('WidgetBridge.createDeepLink', () => {
  const bridge = makeBridge();

  it.each<[WidgetDeepLink, string]>([
    [{ screen: 'Dashboard' }, 'ppt://dashboard'],
    [{ screen: 'Faults' }, 'ppt://faults'],
    [{ screen: 'Faults', faultId: '42' }, 'ppt://faults/42'],
    [{ screen: 'ReportFault' }, 'ppt://fault/report'],
    [{ screen: 'Announcements' }, 'ppt://announcements'],
    [{ screen: 'Announcements', announcementId: 'a1' }, 'ppt://announcements/a1'],
    [{ screen: 'Voting' }, 'ppt://voting'],
    [{ screen: 'Voting', voteId: 'v1' }, 'ppt://voting/v1'],
    [{ screen: 'Documents' }, 'ppt://documents'],
  ])('builds %j', (target, expected) => {
    expect(bridge.createDeepLink(target)).toBe(expected);
  });

  it('round-trips through parseWidgetDeepLink for each screen', () => {
    const targets: WidgetDeepLink[] = [
      { screen: 'Dashboard' },
      { screen: 'Faults', faultId: '42' },
      { screen: 'ReportFault' },
      { screen: 'Announcements', announcementId: 'a1' },
      { screen: 'Voting', voteId: 'v1' },
      { screen: 'Documents' },
    ];
    for (const target of targets) {
      const url = bridge.createDeepLink(target);
      const parsed = bridge.parseWidgetDeepLink(url);
      expect(parsed?.screen).toBe(target.screen);
    }
  });
});

describe('WidgetBridge.getAvailableWidgetTypes', () => {
  const bridge = makeBridge();

  it('exposes exactly the six known widget types with valid metadata', () => {
    const types = bridge.getAvailableWidgetTypes();
    expect(types.map((t) => t.type).sort()).toEqual([...ALL_WIDGET_TYPES].sort());

    for (const entry of types) {
      expect(entry.name.length).toBeGreaterThan(0);
      expect(entry.description.length).toBeGreaterThan(0);
      expect(entry.sizes.length).toBeGreaterThan(0);
      for (const size of entry.sizes) {
        expect(ALL_SIZES.has(size)).toBe(true);
      }
    }
  });
});

describe('WidgetBridge.isWidgetSupported', () => {
  const originalOS = Platform.OS;
  // `Platform.Version` is an accessor on the jest-expo mock, so it is restored
  // via its original property descriptor rather than plain assignment.
  const originalVersionDescriptor = Object.getOwnPropertyDescriptor(Platform, 'Version');

  function setOS(os: typeof Platform.OS): void {
    (Platform as { OS: typeof Platform.OS }).OS = os;
  }

  function setVersion(version: string | number): void {
    Object.defineProperty(Platform, 'Version', { value: version, configurable: true });
  }

  afterEach(() => {
    setOS(originalOS);
    if (originalVersionDescriptor) {
      Object.defineProperty(Platform, 'Version', originalVersionDescriptor);
    }
  });

  it('is true on iOS 14+', async () => {
    setOS('ios');
    setVersion('15.2');
    await expect(makeBridge().isWidgetSupported()).resolves.toBe(true);
  });

  it('is false on iOS below 14', async () => {
    setOS('ios');
    setVersion('13.4');
    await expect(makeBridge().isWidgetSupported()).resolves.toBe(false);
  });

  it('is true on Android', async () => {
    setOS('android');
    await expect(makeBridge().isWidgetSupported()).resolves.toBe(true);
  });

  it('memoizes the first result', async () => {
    setOS('android');
    const bridge = makeBridge();
    const first = await bridge.isWidgetSupported();
    // Flip the platform underneath; the cached answer must not change.
    setOS('ios');
    setVersion('10.0');
    const second = await bridge.isWidgetSupported();
    expect(second).toBe(first);
    expect(second).toBe(true);
  });
});

/**
 * Bridge between React Native and native widget implementations.
 *
 * Epic 49 - Story 49.1: Home Screen Widgets
 *
 * This module provides the interface for communicating between the React Native
 * app and native home screen widgets (iOS WidgetKit / Android App Widgets).
 */
import { NativeModules, Platform } from 'react-native';
import type { WidgetConfig, WidgetData, WidgetDeepLink, WidgetType } from './types';
import { WidgetDataProvider } from './WidgetDataProvider';

// Native module interface (implemented in native code)
interface NativeWidgetModule {
  refreshWidget(widgetId: string, data: string): Promise<void>;
  refreshAllWidgets(): Promise<void>;
  registerForUpdates(widgetId: string, intervalMinutes: number): Promise<void>;
  unregisterFromUpdates(widgetId: string): Promise<void>;
  getInstalledWidgets(): Promise<string[]>;
  isWidgetSupported(): Promise<boolean>;
}

// Get native module or provide mock for development
const NativeWidget: NativeWidgetModule | null = NativeModules.PPTWidget ?? null;

/**
 * Bridge for widget communication between React Native and native platforms.
 */
export class WidgetBridge {
  private dataProvider: WidgetDataProvider;
  private isSupported: boolean | null = null;

  constructor(apiBaseUrl: string) {
    this.dataProvider = new WidgetDataProvider(apiBaseUrl);
  }

  /**
   * Initialize the widget bridge with auth token.
   */
  setAuthToken(token: string | null): void {
    this.dataProvider.setAuthToken(token);
  }

  /**
   * Check if widgets are supported on this platform.
   */
  async isWidgetSupported(): Promise<boolean> {
    if (this.isSupported !== null) {
      return this.isSupported;
    }

    // Widgets require iOS 14+ or Android
    if (Platform.OS === 'ios') {
      // Platform.Version on iOS is a string like "14.0" or "15.2.1"
      const versionString = String(Platform.Version);
      const majorVersion = Number.parseInt(versionString.split('.')[0], 10);
      this.isSupported = !Number.isNaN(majorVersion) && majorVersion >= 14;
    } else if (Platform.OS === 'android') {
      this.isSupported = true;
    } else {
      this.isSupported = false;
    }

    // Also check native module availability
    if (this.isSupported && NativeWidget) {
      try {
        this.isSupported = await NativeWidget.isWidgetSupported();
      } catch {
        this.isSupported = false;
      }
    }

    return this.isSupported;
  }

  /**
   * Configure a new widget.
   *
   * Persistence is all-or-nothing: the config is written up front (so the
   * fetch/cache/native steps can read it back), but if any later step throws
   * the persisted config is rolled back to its prior state. Without this a
   * failed fetch (offline, auth expiry, API 5xx) or a failed native register
   * would leave an orphan config in storage that no widget renders from and
   * that `updateAllWidgets` keeps retrying forever.
   */
  async configureWidget(config: WidgetConfig): Promise<void> {
    // Snapshot the prior state for this id so a failure can be undone:
    // `undefined` means the widget is brand new (roll back by removing it),
    // otherwise restore the previous config verbatim.
    const existingConfigs = await this.dataProvider.getAllWidgetConfigs();
    const priorConfig = existingConfigs.find((c) => c.id === config.id);

    // Save configuration
    await this.dataProvider.saveWidgetConfig(config);

    // Track whether we completed the native background-update registration, so
    // the rollback below knows whether it also has to tear that down.
    let nativeRegistered = false;

    try {
      // Fetch and cache initial data
      const data = await this.dataProvider.fetchWidgetData(config);
      await this.dataProvider.cacheWidgetData(config.id, data);

      // Register for background updates
      if (NativeWidget) {
        await NativeWidget.registerForUpdates(config.id, config.refreshInterval);
        nativeRegistered = true;
        await NativeWidget.refreshWidget(config.id, JSON.stringify(data));
      }
    } catch (error) {
      // Roll back the native background-update registration *before* the
      // persisted config, but only when this is a brand-new widget. If
      // `registerForUpdates` succeeded and a later step (`refreshWidget`) threw,
      // the native side is now tracking a widget whose JS config we are about to
      // remove — leaving it registered is the inverse of the #4257 orphan:
      // a native registration with no JS config to render from that no code
      // path can ever clean up (see `removeWidget`). When `priorConfig` exists
      // we restore it instead of removing, so a JS config still backs the
      // registration and tearing it down would be wrong. Guard the unregister
      // so its own failure can't mask the original error.
      if (nativeRegistered && !priorConfig && NativeWidget) {
        try {
          await NativeWidget.unregisterFromUpdates(config.id);
        } catch {
          // Best-effort teardown; surface the original failure below.
        }
      }

      // Roll back the persisted config so no orphan is left behind. Guard the
      // rollback itself so a storage failure here can't mask the original
      // error that the caller needs to see.
      try {
        if (priorConfig) {
          await this.dataProvider.saveWidgetConfig(priorConfig);
        } else {
          await this.dataProvider.removeWidgetConfig(config.id);
        }
      } catch {
        // Best-effort rollback; surface the original failure below.
      }
      throw error;
    }
  }

  /**
   * Remove a widget configuration.
   *
   * Teardown order mirrors `configureWidget`'s setup: the native
   * registration is torn down *before* the persisted config is deleted. If
   * native unregister throws (and it is the step most likely to — it crosses
   * the RN bridge into WidgetKit / AppWidgetManager) the config is left
   * untouched, so `updateAllWidgets` can keep refreshing the widget and a
   * later retry can complete the removal. Deleting the config first would
   * leave the inverse of the #4257 orphan bug: a widget still registered for
   * background updates natively with no JS config to render from, which no
   * code path can ever clean up.
   */
  async removeWidget(widgetId: string): Promise<void> {
    if (NativeWidget) {
      await NativeWidget.unregisterFromUpdates(widgetId);
    }

    await this.dataProvider.removeWidgetConfig(widgetId);
  }

  /**
   * Update a specific widget with fresh data.
   */
  async updateWidget(widgetId: string): Promise<WidgetData | null> {
    const configs = await this.dataProvider.getAllWidgetConfigs();
    const config = configs.find((c) => c.id === widgetId);

    if (!config) {
      return null;
    }

    try {
      const data = await this.dataProvider.fetchWidgetData(config);
      await this.dataProvider.cacheWidgetData(widgetId, data);

      if (NativeWidget) {
        await NativeWidget.refreshWidget(widgetId, JSON.stringify(data));
      }

      return data;
    } catch {
      // Return cached data on failure
      return this.dataProvider.getCachedWidgetData(widgetId);
    }
  }

  /**
   * Update all configured widgets.
   */
  async updateAllWidgets(): Promise<void> {
    const results = await this.dataProvider.updateAllWidgets();

    if (NativeWidget) {
      // Refresh each widget independently: a single widget's native refresh
      // failure (one bad payload, a transient native-side error) must NOT abort
      // the remaining refreshes. Previously the loop `await`ed each
      // `refreshWidget` with no guard, so the first rejection threw out of the
      // loop and left every later widget stale. Isolate each call and surface
      // the per-widget error instead (mirrors the per-widget fallback in
      // `WidgetDataProvider.updateAllWidgets`).
      for (const [widgetId, data] of results) {
        try {
          await NativeWidget.refreshWidget(widgetId, JSON.stringify(data));
        } catch (error) {
          console.warn(`Failed to refresh widget ${widgetId}:`, error);
        }
      }
    }
  }

  /**
   * Get list of installed widget IDs.
   */
  async getInstalledWidgets(): Promise<string[]> {
    if (NativeWidget) {
      return NativeWidget.getInstalledWidgets();
    }
    return [];
  }

  /**
   * Get all widget configurations.
   */
  async getAllConfigs(): Promise<WidgetConfig[]> {
    return this.dataProvider.getAllWidgetConfigs();
  }

  /**
   * Get cached data for a widget.
   */
  async getCachedData(widgetId: string): Promise<WidgetData | null> {
    return this.dataProvider.getCachedWidgetData(widgetId);
  }

  /**
   * Handle deep link from widget tap.
   */
  parseWidgetDeepLink(url: string): WidgetDeepLink | null {
    try {
      const parsed = new URL(url);

      if (parsed.protocol !== 'ppt:') {
        return null;
      }

      const path = parsed.hostname + parsed.pathname;

      // Extract query parameters
      const queryParams: Record<string, string> = {};
      parsed.searchParams.forEach((value, key) => {
        queryParams[key] = value;
      });

      // Extract ID from path if present (e.g., "faults/123" -> "123")
      const pathSegments = path.split('/');
      const baseRoute = pathSegments[0];
      const entityId = pathSegments[1];

      switch (baseRoute) {
        case 'dashboard':
          return { screen: 'Dashboard', query: queryParams };
        case 'faults':
          return { screen: 'Faults', faultId: entityId, query: queryParams };
        case 'fault':
          if (pathSegments[1] === 'report') {
            return { screen: 'ReportFault', query: queryParams };
          }
          return null;
        case 'announcements':
          return { screen: 'Announcements', announcementId: entityId, query: queryParams };
        case 'voting':
          return { screen: 'Voting', voteId: entityId, query: queryParams };
        case 'documents':
          return { screen: 'Documents', query: queryParams };
        default:
          return null;
      }
    } catch {
      // Invalid URL format
      return null;
    }
  }

  /**
   * Create deep link URL for a screen.
   */
  createDeepLink(target: WidgetDeepLink): string {
    switch (target.screen) {
      case 'Dashboard':
        return 'ppt://dashboard';
      case 'Faults':
        return target.faultId ? `ppt://faults/${target.faultId}` : 'ppt://faults';
      case 'ReportFault':
        return 'ppt://fault/report';
      case 'Announcements':
        return target.announcementId
          ? `ppt://announcements/${target.announcementId}`
          : 'ppt://announcements';
      case 'Voting':
        return target.voteId ? `ppt://voting/${target.voteId}` : 'ppt://voting';
      case 'Documents':
        return 'ppt://documents';
    }
  }

  /**
   * Get available widget types with metadata.
   */
  getAvailableWidgetTypes(): Array<{
    type: WidgetType;
    name: string;
    description: string;
    sizes: Array<'small' | 'medium' | 'large'>;
  }> {
    return [
      {
        type: 'notifications_count',
        name: 'Notifications',
        description: 'Shows unread notification count',
        sizes: ['small'],
      },
      {
        type: 'latest_announcement',
        name: 'Latest Announcement',
        description: 'Shows the most recent announcement',
        sizes: ['medium', 'large'],
      },
      {
        type: 'pending_votes',
        name: 'Pending Votes',
        description: 'Shows votes awaiting your input',
        sizes: ['small', 'medium'],
      },
      {
        type: 'active_faults',
        name: 'Active Faults',
        description: 'Shows recently reported faults',
        sizes: ['small', 'medium', 'large'],
      },
      {
        type: 'upcoming_meetings',
        name: 'Upcoming Meetings',
        description: 'Shows scheduled building meetings',
        sizes: ['medium', 'large'],
      },
      {
        type: 'quick_actions',
        name: 'Quick Actions',
        description: 'Quick access to common actions',
        sizes: ['small', 'medium'],
      },
    ];
  }
}

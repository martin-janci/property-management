/**
 * Widget data provider for fetching and updating widget content.
 *
 * Epic 49 - Story 49.1: Home Screen Widgets
 */
import AsyncStorage from '@react-native-async-storage/async-storage';
import i18n from 'i18next';

import { WIDGET_CONFIG_KEY, WIDGET_DATA_KEY } from '../services/localCacheKeys';
import { resolveTenantId } from '../utils/session';
import type {
  ActiveFaultsWidgetData,
  AnnouncementWidgetData,
  NotificationsWidgetData,
  PendingVotesWidgetData,
  QuickActionsWidgetData,
  UpcomingMeetingsWidgetData,
  WidgetConfig,
  WidgetData,
  WidgetType,
} from './types';

/**
 * Localize a user-facing widget string through the shared i18next singleton
 * (the same instance configured in `../i18n`). `WidgetDataProvider` is a plain
 * class driven from background tasks rather than a React component, so —
 * mirroring `../i18n/format.ts`, `../voice/VoiceCommands.ts` and
 * `../nfc/NFCAccessController.ts` — it reads the app's *active* language from
 * the singleton instead of the `useTranslation` hook. The `defaultValue`
 * fallback keeps the widget legible if the key is ever missing.
 */
function t(key: string, defaultValue: string): string {
  return i18n.t(`widgets.${key}`, { defaultValue });
}

/**
 * Provides data for home screen widgets.
 */
export class WidgetDataProvider {
  private apiBaseUrl: string;
  private authToken: string | null = null;

  constructor(apiBaseUrl: string) {
    this.apiBaseUrl = apiBaseUrl;
  }

  /**
   * Set authentication token for API requests.
   */
  setAuthToken(token: string | null): void {
    this.authToken = token;
  }

  /**
   * Fetch widget data based on widget type.
   */
  async fetchWidgetData(config: WidgetConfig): Promise<WidgetData> {
    switch (config.type) {
      case 'notifications_count':
        return this.fetchNotificationsData(config.buildingId);
      case 'latest_announcement':
        return this.fetchAnnouncementData(config.buildingId);
      case 'pending_votes':
        return this.fetchPendingVotesData(config.buildingId);
      case 'active_faults':
        return this.fetchActiveFaultsData(config.buildingId);
      case 'upcoming_meetings':
        return this.fetchUpcomingMeetingsData(config.buildingId);
      case 'quick_actions':
        return this.fetchQuickActionsData();
    }
  }

  /**
   * Save widget configuration.
   */
  async saveWidgetConfig(config: WidgetConfig): Promise<void> {
    const configs = await this.getAllWidgetConfigs();
    const existingIndex = configs.findIndex((c) => c.id === config.id);

    if (existingIndex >= 0) {
      configs[existingIndex] = config;
    } else {
      configs.push(config);
    }

    await AsyncStorage.setItem(WIDGET_CONFIG_KEY, JSON.stringify(configs));
  }

  /**
   * Remove widget configuration.
   */
  async removeWidgetConfig(widgetId: string): Promise<void> {
    const configs = await this.getAllWidgetConfigs();
    const filtered = configs.filter((c) => c.id !== widgetId);
    await AsyncStorage.setItem(WIDGET_CONFIG_KEY, JSON.stringify(filtered));

    // Also remove cached data
    const allData = await this.getAllCachedData();
    delete allData[widgetId];
    await AsyncStorage.setItem(WIDGET_DATA_KEY, JSON.stringify(allData));
  }

  /**
   * Get all widget configurations.
   */
  async getAllWidgetConfigs(): Promise<WidgetConfig[]> {
    const stored = await AsyncStorage.getItem(WIDGET_CONFIG_KEY);
    return this.safeParse<WidgetConfig[]>(stored, []);
  }

  /**
   * Cache widget data for offline access.
   */
  async cacheWidgetData(widgetId: string, data: WidgetData): Promise<void> {
    const allData = await this.getAllCachedData();
    allData[widgetId] = {
      data,
      cachedAt: new Date().toISOString(),
    };
    await AsyncStorage.setItem(WIDGET_DATA_KEY, JSON.stringify(allData));
  }

  /**
   * Get cached widget data.
   */
  async getCachedWidgetData(widgetId: string, maxAgeMinutes?: number): Promise<WidgetData | null> {
    const allData = await this.getAllCachedData();
    const cached = allData[widgetId];

    if (!cached) {
      return null;
    }

    // Check cache age if maxAgeMinutes is specified
    if (maxAgeMinutes !== undefined) {
      const cachedTime = new Date(cached.cachedAt).getTime();
      const now = Date.now();
      const ageMinutes = (now - cachedTime) / (60 * 1000);

      if (ageMinutes > maxAgeMinutes) {
        return null; // Cache expired
      }
    }

    return cached.data;
  }

  /**
   * Update all widgets in the background.
   * Uses Promise.allSettled to fetch all widgets concurrently without race conditions.
   */
  async updateAllWidgets(): Promise<Map<string, WidgetData>> {
    const configs = await this.getAllWidgetConfigs();
    const results = new Map<string, WidgetData>();

    // Fetch all widgets concurrently
    const fetchPromises = configs.map(async (config) => {
      try {
        const data = await this.fetchWidgetData(config);
        return { config, data, success: true as const };
      } catch (error) {
        console.warn(`Failed to fetch widget ${config.id}:`, error);
        return { config, error, success: false as const };
      }
    });

    const settledResults = await Promise.allSettled(fetchPromises);

    // Process results sequentially to avoid AsyncStorage race conditions
    for (const settled of settledResults) {
      if (settled.status === 'fulfilled') {
        const result = settled.value;
        if (result.success) {
          await this.cacheWidgetData(result.config.id, result.data);
          results.set(result.config.id, result.data);
        } else {
          // Use cached data on failure
          const cached = await this.getCachedWidgetData(result.config.id);
          if (cached) {
            results.set(result.config.id, cached);
          }
        }
      }
    }

    return results;
  }

  /**
   * Get default widget configurations.
   */
  getDefaultWidgetConfigs(): WidgetConfig[] {
    return [
      {
        id: 'widget-notifications-default',
        type: 'notifications_count' as WidgetType,
        size: 'small',
        refreshInterval: 15,
      },
      {
        id: 'widget-announcement-default',
        type: 'latest_announcement' as WidgetType,
        size: 'medium',
        refreshInterval: 30,
      },
      {
        id: 'widget-quick-actions-default',
        type: 'quick_actions' as WidgetType,
        size: 'small',
        refreshInterval: 60,
      },
    ];
  }

  // Private methods for fetching specific widget data

  // Each fetcher maps onto a real api-server list endpoint and derives the
  // widget summary client-side. (The widget originally called five
  // purpose-built `/summary`, `/latest`, `/pending`, `/active`, `/upcoming`
  // endpoints that the api-server never implemented, so every widget 404'd.)

  /**
   * `GET /api/v1/users/me/notification-preferences/granular/groups` — the
   * same inbox the Notifications screen reads. Defaults to unread groups
   * only; `totalUnread` is the server-side unread group count. The inbox is
   * per-user, not per-building, so `buildingId` is not applied.
   */
  private async fetchNotificationsData(_buildingId?: string): Promise<NotificationsWidgetData> {
    const response = await this.apiRequest<{
      groups?: Array<{ group?: { entityType?: string; isRead?: boolean } }>;
      totalUnread?: number;
    }>('/api/v1/users/me/notification-preferences/granular/groups?limit=100');

    const categories = { announcements: 0, faults: 0, votes: 0, documents: 0, messages: 0 };
    for (const item of response.groups ?? []) {
      if (item.group?.isRead) continue;
      switch (item.group?.entityType) {
        case 'announcement':
          categories.announcements += 1;
          break;
        case 'fault':
          categories.faults += 1;
          break;
        case 'vote':
          categories.votes += 1;
          break;
        case 'document':
          categories.documents += 1;
          break;
        case 'message':
          categories.messages += 1;
          break;
      }
    }

    return {
      type: 'notifications_count',
      unreadCount: response.totalUnread ?? 0,
      categories,
    };
  }

  /**
   * `GET /api/v1/announcements/published?limit=1` — newest published
   * announcement of the caller's organization (no building filter exists on
   * this endpoint; `AnnouncementSummary` carries no body or building name).
   */
  private async fetchAnnouncementData(_buildingId?: string): Promise<AnnouncementWidgetData> {
    const response = await this.apiRequest<{
      announcements?: Array<{ id: string; title: string; published_at?: string | null }>;
    }>('/api/v1/announcements/published?limit=1');
    const latest = response.announcements?.[0];

    return {
      type: 'latest_announcement',
      id: latest?.id ?? '',
      title: latest?.title ?? t('data.noAnnouncements', 'No announcements'),
      preview: '',
      createdAt: latest?.published_at ?? new Date().toISOString(),
      isUrgent: false,
      buildingName: '',
    };
  }

  /** `GET /api/v1/voting?status=active` → `VoteSummary[]`. */
  private async fetchPendingVotesData(buildingId?: string): Promise<PendingVotesWidgetData> {
    const query = new URLSearchParams({ status: 'active' });
    if (buildingId) query.set('building_id', buildingId);
    const votes = await this.apiRequest<
      Array<{ id: string; title: string; end_at: string }> | undefined
    >(`/api/v1/voting?${query.toString()}`);
    const list = Array.isArray(votes) ? votes : [];

    return {
      type: 'pending_votes',
      pendingCount: list.length,
      votes: list.map((v) => ({
        id: v.id,
        title: v.title,
        endDate: v.end_at,
        buildingName: '',
      })),
    };
  }

  /**
   * `GET /api/v1/faults` → `{ faults: FaultSummary[], count }`. The endpoint
   * accepts a single `status`, so "active" (anything not resolved/closed) is
   * filtered client-side.
   */
  private async fetchActiveFaultsData(buildingId?: string): Promise<ActiveFaultsWidgetData> {
    const query = new URLSearchParams({ limit: '100', sort_by: 'created_at', sort_order: 'desc' });
    if (buildingId) query.set('building_id', buildingId);
    const response = await this.apiRequest<{
      faults?: Array<{ id: string; title: string; status: string; created_at: string }>;
    }>(`/api/v1/faults?${query.toString()}`);

    const active = (response.faults ?? []).filter(
      (f) => f.status !== 'resolved' && f.status !== 'closed'
    );

    return {
      type: 'active_faults',
      activeCount: active.length,
      recentFaults: active.slice(0, 5).map((f) => ({
        id: f.id,
        title: f.title,
        status:
          f.status === 'in_progress'
            ? 'in_progress'
            : f.status === 'waiting_parts'
              ? 'awaiting_parts'
              : 'open',
        reportedAt: f.created_at,
      })),
    };
  }

  /**
   * `GET /api/v1/board-meetings?status=scheduled&from_date=<now>` →
   * `MeetingSummary[]`, sorted soonest-first client-side.
   */
  private async fetchUpcomingMeetingsData(
    buildingId?: string
  ): Promise<UpcomingMeetingsWidgetData> {
    const query = new URLSearchParams({
      status: 'scheduled',
      from_date: new Date().toISOString(),
    });
    if (buildingId) query.set('building_id', buildingId);
    const meetings = await this.apiRequest<
      | Array<{ id: string; title: string; scheduled_start: string; location_type?: string | null }>
      | undefined
    >(`/api/v1/board-meetings?${query.toString()}`);
    const list = (Array.isArray(meetings) ? meetings : [])
      .slice()
      .sort((a, b) => Date.parse(a.scheduled_start) - Date.parse(b.scheduled_start));

    return {
      type: 'upcoming_meetings',
      upcomingCount: list.length,
      meetings: list.map((m) => ({
        id: m.id,
        title: m.title,
        date: m.scheduled_start,
        location: m.location_type ?? '',
      })),
    };
  }

  private async fetchQuickActionsData(): Promise<QuickActionsWidgetData> {
    return {
      type: 'quick_actions',
      actions: [
        {
          id: 'report-fault',
          label: t('quickActions.reportFault', 'Report Fault'),
          icon: '🔧',
          deepLink: 'ppt://fault/report',
        },
        {
          id: 'view-announcements',
          label: t('quickActions.announcements', 'Announcements'),
          icon: '📢',
          deepLink: 'ppt://announcements',
        },
        {
          id: 'vote',
          label: t('quickActions.vote', 'Vote'),
          icon: '🗳️',
          deepLink: 'ppt://voting',
        },
        {
          id: 'documents',
          label: t('quickActions.documents', 'Documents'),
          icon: '📄',
          deepLink: 'ppt://documents',
        },
      ],
    };
  }

  private async getAllCachedData(): Promise<
    Record<string, { data: WidgetData; cachedAt: string }>
  > {
    const stored = await AsyncStorage.getItem(WIDGET_DATA_KEY);
    return this.safeParse<Record<string, { data: WidgetData; cachedAt: string }>>(stored, {});
  }

  /**
   * Parse a value read from AsyncStorage, falling back to `fallback` when the
   * value is absent or corrupt. Stored blobs can be truncated by a killed
   * write or mangled by a bad migration; an unguarded `JSON.parse` would throw
   * a `SyntaxError` that crashes the widget. Degrade to the empty state
   * instead so the next write can overwrite the bad blob.
   */
  private safeParse<T>(stored: string | null, fallback: T): T {
    if (!stored) {
      return fallback;
    }
    try {
      return JSON.parse(stored) as T;
    } catch (error) {
      if (__DEV__) {
        console.warn('Widget storage held a corrupt value; ignoring it:', error);
      }
      return fallback;
    }
  }

  private async apiRequest<T>(endpoint: string): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
    };

    if (this.authToken) {
      headers.Authorization = `Bearer ${this.authToken}`;
    }
    // Tenant-scoped routes (RlsConnection: voting, board-meetings, published
    // announcements) reject requests without X-Tenant-ID — mirror apiRequest.
    const tenantId = await resolveTenantId(this.authToken);
    if (tenantId) {
      headers['X-Tenant-ID'] = tenantId;
    }

    try {
      const response = await fetch(`${this.apiBaseUrl}${endpoint}`, {
        method: 'GET',
        headers,
      });

      if (!response.ok) {
        throw new Error(`API request failed: ${response.status}`);
      }

      return response.json();
    } catch (error) {
      // Log error for debugging; in production, integrate with error reporting.
      if (__DEV__) {
        console.error(`Widget API request failed for ${endpoint}:`, error);
      }
      // Surface the failure to the caller. Previously this swallowed the error
      // and returned `{} as T`, which made a failed fetch indistinguishable
      // from a successful fetch of empty data — silently defeating the
      // cache-fallback path in `updateAllWidgets` and hiding outages behind
      // zeroed widget content. Re-throwing lets callers fall back to cached
      // data (or report the error) instead.
      throw error instanceof Error ? error : new Error(`Widget API request failed for ${endpoint}`);
    }
  }
}

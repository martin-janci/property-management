/**
 * Sentiment Analysis Feature Types (Epic 13, Story 13.2)
 *
 * Response/request shapes mirror the backend `db::models::sentiment` structs,
 * which serialize in snake_case (no `rename_all`), so fields here are snake_case.
 */

export interface SentimentTrend {
  id: string;
  organization_id: string;
  building_id: string | null;
  date: string;
  avg_sentiment: number;
  message_count: number;
  negative_count: number;
  neutral_count: number;
  positive_count: number;
  created_at: string;
  updated_at: string;
}

export interface SentimentAlert {
  id: string;
  organization_id: string;
  building_id: string | null;
  alert_type: string;
  threshold_breached: number;
  current_sentiment: number;
  previous_sentiment: number | null;
  sample_message_ids: string[];
  acknowledged: boolean;
  acknowledged_by: string | null;
  acknowledged_at: string | null;
  created_at: string;
}

export interface SentimentThresholds {
  id: string;
  organization_id: string;
  negative_threshold: number;
  alert_on_spike: boolean;
  spike_threshold_change: number;
  min_messages_for_alert: number;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface SentimentDashboard {
  organization_avg: number;
  trends: SentimentTrend[];
  recent_alerts: SentimentAlert[];
}

export interface UpdateSentimentThresholdsRequest {
  negative_threshold?: number;
  alert_on_spike?: boolean;
  spike_threshold_change?: number;
  min_messages_for_alert?: number;
  enabled?: boolean;
}

export interface SentimentTrendQuery {
  buildingId?: string;
  fromDate?: string;
  toDate?: string;
  limit?: number;
}

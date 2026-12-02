/// <reference types="vitest/globals" />
/**
 * Regression test: the alerts panel must read the snake_case wire shape the
 * backend sends (`db::models::sentiment::SentimentAlert` has no `rename_all`).
 * Before the fix it read `alert.currentSentiment.toFixed(2)`, which threw a
 * TypeError as soon as one alert was returned.
 */
import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { SentimentAlert } from '../types';
import { SentimentAlertsPanel } from './SentimentAlertsPanel';

const alert: SentimentAlert = {
  id: 'alert-1',
  organization_id: 'org-1',
  building_id: null,
  alert_type: 'spike_negative',
  threshold_breached: -0.3,
  current_sentiment: -0.6,
  previous_sentiment: null,
  sample_message_ids: [],
  acknowledged: false,
  acknowledged_by: null,
  acknowledged_at: null,
  created_at: '2026-12-01T10:00:00Z',
};

describe('SentimentAlertsPanel', () => {
  it('renders an alert from the snake_case wire shape', () => {
    render(
      <SentimentAlertsPanel
        alerts={[alert]}
        isLoading={false}
        pendingAcknowledgeId={null}
        onAcknowledge={vi.fn()}
      />
    );
    expect(screen.getByText(/-0\.60/)).toBeTruthy();
    expect(screen.getByText(/-0\.30/)).toBeTruthy();
  });
});

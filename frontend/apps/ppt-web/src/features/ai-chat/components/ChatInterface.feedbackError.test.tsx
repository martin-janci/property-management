/**
 * ChatInterface — message-feedback failure path (code-review finding:
 * ppt-web-ui-aichat-mutation-err-swallowed).
 *
 * Regression: `handleFeedback` awaited `messageFeedback.mutateAsync` inside a
 * try/catch whose `catch` block discarded the error with a bare comment
 * ("// Error handling") — and nothing in the UI rendered the `messageFeedback`
 * error state. Worse, `ChatMessageBubble` optimistically flips its local
 * `feedbackGiven` state the moment the button is clicked, so a FAILED feedback
 * POST still painted the thumb as "given": the user was shown success for a
 * request that silently failed.
 *
 * The fix renders an error banner bound to `messageFeedback.isError`, mirroring
 * the existing `sendMessage.isError` / `deleteSession.isError` banners. This
 * test drives the real hooks through a recording axios adapter: it opens a
 * session with one assistant message, clicks the "helpful" thumb, fails the
 * feedback POST with a non-retryable 403, and asserts the banner surfaces.
 */
/// <reference types="vitest/globals" />
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { AxiosAdapter, AxiosResponse } from 'axios';
import { AxiosHeaders } from 'axios';
import type { ReactNode } from 'react';
import { configureApiClient, resetApiClient } from '../../../lib/api';
import { ChatInterface } from './ChatInterface';

const SESSION_ID = 's-1';
const MESSAGE_ID = 'm-assistant-1';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => {
      const translations: Record<string, string> = {
        'aiChat.helpful': 'Helpful',
        'aiChat.notHelpful': 'Not helpful',
        'aiChat.wasHelpful': 'Was this helpful?',
        // The feedback banner reuses the existing, parity-complete generic key
        // `common.submitFailed` rather than introducing a new AI-chat string.
        'common.submitFailed': 'Submit failed',
        'aiChat.sendError': 'Failed to send message',
        'aiChat.deleteError': 'Failed to delete conversation',
        'aiChat.messageLog': 'Message log',
      };
      if (key === 'aiChat.messageFrom') return `Message from ${opts?.role ?? ''}`;
      if (key === 'aiChat.messageCount') return `${opts?.count ?? 0} messages`;
      return translations[key] || key;
    },
  }),
}));

interface RecordedRequest {
  url?: string;
  method?: string;
}

/**
 * Routing adapter: lists one session, returns one assistant message for that
 * session, fails the feedback POST with `feedbackStatus`, and records every
 * outbound request.
 */
function routingAdapter(feedbackStatus = 403): {
  adapter: AxiosAdapter;
  requests: () => RecordedRequest[];
} {
  const seen: RecordedRequest[] = [];
  const reply = (config: Parameters<AxiosAdapter>[0], data: unknown, status: number) => {
    const response: AxiosResponse = {
      data,
      status,
      statusText: status >= 400 ? 'Error' : 'OK',
      headers: {},
      config,
    };
    if (status >= 400) {
      return Promise.reject(
        Object.assign(new Error(`Request failed with status code ${status}`), {
          isAxiosError: true,
          response,
          config,
        })
      );
    }
    return Promise.resolve(response);
  };

  const adapter: AxiosAdapter = (config) => {
    const method = (config.method || 'get').toLowerCase();
    const url = config.url || '';
    AxiosHeaders.from(config.headers); // touch headers like the real client does
    seen.push({ url, method });

    if (method === 'get' && url === '/ai/chat/sessions') {
      return reply(
        config,
        {
          sessions: [
            {
              id: SESSION_ID,
              title: 'Open faults',
              messageCount: 1,
              createdAt: '2026-01-01T00:00:00Z',
              lastMessageAt: '2026-01-01T00:00:00Z',
            },
          ],
        },
        200
      );
    }
    if (method === 'get' && /\/ai\/chat\/sessions\/.+\/messages$/.test(url)) {
      return reply(
        config,
        {
          messages: [
            {
              id: MESSAGE_ID,
              sessionId: SESSION_ID,
              role: 'assistant',
              content: 'There are 3 open faults.',
              sources: [],
              escalated: false,
              createdAt: '2026-01-01T00:00:01Z',
            },
          ],
        },
        200
      );
    }
    if (method === 'post' && /\/ai\/chat\/messages\/.+\/feedback$/.test(url)) {
      return reply(config, {}, feedbackStatus);
    }
    return reply(config, {}, 200);
  };
  return { adapter, requests: () => seen };
}

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false, gcTime: 0 },
      mutations: { retry: false },
    },
  });
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
}

function feedbackRequests(requests: RecordedRequest[]): RecordedRequest[] {
  return requests.filter((r) => r.method === 'post' && (r.url || '').includes('/feedback'));
}

describe('ChatInterface — failed message feedback', () => {
  beforeAll(() => {
    Element.prototype.scrollIntoView = vi.fn();
  });

  beforeEach(() => {
    resetApiClient();
  });

  afterEach(() => {
    resetApiClient();
  });

  it('surfaces a feedback-submit failure in an error banner', async () => {
    const user = userEvent.setup();
    const instance = configureApiClient({ getToken: () => 'tok' });
    const { adapter, requests } = routingAdapter(403);
    instance.defaults.adapter = adapter;

    render(<ChatInterface initialSessionId={SESSION_ID} />, { wrapper: createWrapper() });

    // The assistant message renders once the messages query resolves, exposing
    // its feedback thumbs.
    const helpfulButton = await screen.findByLabelText('Helpful');
    await user.click(helpfulButton);

    // The feedback POST must have gone out...
    await waitFor(() => expect(feedbackRequests(requests())).toHaveLength(1));
    expect(feedbackRequests(requests())[0].url).toBe(`/ai/chat/messages/${MESSAGE_ID}/feedback`);

    // ...and its failure must reach the user via the error banner rather than
    // being silently swallowed.
    expect(await screen.findByText('Submit failed')).toBeInTheDocument();
  });
});

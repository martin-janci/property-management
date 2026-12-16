/**
 * ThreadDetailScreen (UC-05.4 / 05.5).
 *
 * Conversation view with a compose input.
 *
 * Wired to `GET /api/v1/messages/threads/{id}` (returns a
 * `ThreadDetailResponse { thread, participants, messages, messageCount }`) and
 * `POST /api/v1/messages/threads/{id}/messages` for sending. The messaging
 * response structs use `#[serde(rename_all = "camelCase")]`, so the wire format
 * is camelCase (see `MessageWithSender`, `ParticipantInfo`). `fromMe` is derived
 * by comparing each message's `sender.id` to the authenticated user id
 * (`useAuth().user.id`). The response is consumed without a generated client,
 * so it is validated defensively.
 */

import type { MessageWithSender, ParticipantInfo, ThreadDetailResponse } from '@ppt/api-client';
import { useCallback, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  KeyboardAvoidingView,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import { QueryErrorBanner } from '../../components/QueryErrorBanner';
import { useAuth } from '../../contexts/AuthContext';
import { useApiMutation, useApiQuery } from '../../hooks/useApi';
import { formatTime } from '../../i18n/format';
import { warnIfListDegraded, warnIfParseFailed } from '../shared/parserWarnings';
import { colors, screenStyles as s } from '../shared/screenStyles';

export interface Message {
  id: string;
  body: string;
  sentAt: string;
  fromMe: boolean;
  authorName: string;
}

/**
 * `ParticipantInfo` (camelCase wire format), typed against the generated
 * `@ppt/api-client` payload so backend field renames surface at compile time.
 * Relaxed to `Partial` (only `id` required) because the shape is validated
 * defensively at runtime.
 */
type ApiParticipant = Partial<ParticipantInfo> & Pick<ParticipantInfo, 'id'>;

/** `MessageWithSender` fields consumed by this screen (camelCase wire format). */
type ApiMessage = Pick<MessageWithSender, 'id' | 'content' | 'createdAt'> & {
  sender?: ApiParticipant;
};

/** Validated subset of the generated `ThreadDetailResponse` envelope. */
interface ApiThreadDetail {
  participants?: ApiParticipant[];
  messages?: ApiMessage[];
}

function participantName(p: ApiParticipant | undefined): string {
  if (!p) return '';
  const full = `${p.firstName ?? ''} ${p.lastName ?? ''}`.trim();
  return full || p.email || '';
}

/** Derive the conversation title from the thread's other participants. */
export function threadTitle(detail: ApiThreadDetail | null, fallback: string): string {
  const people = detail?.participants ?? [];
  if (people.length === 0) return fallback;
  const [first, ...rest] = people;
  const name = participantName(first) || fallback;
  return rest.length > 0 ? `${name} +${rest.length}` : name;
}

function isApiMessage(value: unknown): value is ApiMessage {
  if (typeof value !== 'object' || value === null) return false;
  const v = value as Record<string, unknown>;
  return typeof v.id === 'string' && typeof v.content === 'string';
}

/** Validate the raw `GET .../threads/{id}` body, or null on a bad shape. */
export function parseThreadDetail(data: unknown): ApiThreadDetail | null {
  const parsed = parseThreadDetailInner(data);
  warnIfParseFailed('parseThreadDetail', data, parsed);
  return parsed;
}

function parseThreadDetailInner(data: unknown): ApiThreadDetail | null {
  if (typeof data !== 'object' || data === null) return null;
  const v = data as Record<string, unknown>;
  const rawMessages = v['messages' satisfies keyof ThreadDetailResponse];
  const candidates: unknown[] | null = Array.isArray(rawMessages) ? rawMessages : null;
  const messages = (candidates ?? []).filter(isApiMessage);
  warnIfListDegraded('parseThreadDetail.messages', rawMessages, candidates, messages.length);
  const rawParticipants = v['participants' satisfies keyof ThreadDetailResponse];
  return {
    participants: Array.isArray(rawParticipants) ? (rawParticipants as ApiParticipant[]) : [],
    messages,
  };
}

/**
 * Sort key for a message timestamp, resilient to a malformed `createdAt`.
 * `isApiMessage` only shape-checks `id` + `content`, so `sentAt` may be a
 * non-date string (e.g. `'x'`); `new Date(bad).getTime()` is `NaN`, which
 * makes the comparator non-deterministic. Anomalous rows sink to the end.
 */
function sentAtSortKey(sentAt: string): number {
  const ms = new Date(sentAt).getTime();
  return Number.isNaN(ms) ? Number.POSITIVE_INFINITY : ms;
}

/**
 * Format a message timestamp for the bubble, or `''` when the value isn't a
 * valid date. Guards against a malformed `createdAt` (not shape-validated by
 * `isApiMessage`) rendering the literal string "Invalid Date". Exported for
 * unit testing.
 */
export function formatMessageTime(sentAt: string): string {
  const d = new Date(sentAt);
  if (Number.isNaN(d.getTime())) return '';
  return formatTime(d, { hour: '2-digit', minute: '2-digit' });
}

/** Author labels for messages, injected by the screen from i18n so the pure
 *  mapper stays translation-agnostic (and unit-testable without an i18n
 *  runtime). Defaults keep the English wording when omitted. */
export interface AuthorLabels {
  /** Shown for the current user's own messages. */
  you: string;
  /** Fallback when a sender has no resolvable name. */
  participant: string;
}

/** Map api-server messages onto UI bubbles, oldest first. `currentUserId`
 *  drives the `fromMe` flag. `labels` supplies the localized author strings.
 *  Exported for unit testing. */
export function toUiMessages(
  detail: ApiThreadDetail | null,
  currentUserId?: string,
  labels: AuthorLabels = { you: 'You', participant: 'Participant' }
): Message[] {
  return (detail?.messages ?? [])
    .map((m) => {
      const fromMe = !!currentUserId && m.sender?.id === currentUserId;
      return {
        id: m.id,
        body: m.content,
        sentAt: m.createdAt,
        fromMe,
        authorName: fromMe ? labels.you : participantName(m.sender) || labels.participant,
      };
    })
    .sort((a, b) => {
      const ka = sentAtSortKey(a.sentAt);
      const kb = sentAtSortKey(b.sentAt);
      return ka === kb ? 0 : ka - kb;
    });
}

/** Page size requested from `GET .../threads/{id}` (the api-server caps at 100). */
export const MESSAGE_PAGE_SIZE = 100;

/**
 * Offset of the newest page of a thread, or `null` when the first page already
 * holds every message (or the body carries no usable `messageCount`).
 * Exported for unit testing.
 */
export function latestPageOffset(data: unknown): number | null {
  if (typeof data !== 'object' || data === null) return null;
  const count = (data as Record<string, unknown>)[
    'messageCount' satisfies keyof ThreadDetailResponse
  ];
  if (typeof count !== 'number' || !Number.isFinite(count)) return null;
  return count > MESSAGE_PAGE_SIZE ? Math.floor(count) - MESSAGE_PAGE_SIZE : null;
}

interface ThreadDetailScreenProps {
  threadId?: string;
  participantName?: string;
  onBack?: () => void;
}

export function ThreadDetailScreen({
  threadId,
  participantName: participantNameProp,
  onBack,
}: ThreadDetailScreenProps) {
  const { t } = useTranslation();
  const { user } = useAuth();
  const [draft, setDraft] = useState('');

  // `GET .../threads/{id}` pages messages OLDEST-first (`ORDER BY created_at
  // ASC LIMIT ? OFFSET ?`, default 50, max 100). Reading only the first page
  // froze a long conversation on its oldest messages: anything past the page
  // size — including the message the user just sent — never rendered. Read the
  // first page for `messageCount`, and when the thread is longer than a page
  // read the LAST page instead.
  const firstPage = useApiQuery<unknown>(
    ['messages', 'thread', threadId],
    `/api/v1/messages/threads/${threadId ?? ''}?limit=${MESSAGE_PAGE_SIZE}`,
    { staleTime: 15_000, enabled: !!threadId }
  );
  const tailOffset = latestPageOffset(firstPage.data);
  const tailPage = useApiQuery<unknown>(
    ['messages', 'thread', threadId, 'tail', tailOffset],
    `/api/v1/messages/threads/${threadId ?? ''}?limit=${MESSAGE_PAGE_SIZE}&offset=${tailOffset ?? 0}`,
    {
      staleTime: 15_000,
      enabled: !!threadId && tailOffset !== null,
      // Keep the previous tail on screen while the next one loads (the offset,
      // and so the query key, moves every time a message is added).
      placeholderData: (previous: unknown) => previous,
    }
  );
  const hasTail = tailOffset !== null;
  const data = hasTail ? tailPage.data : firstPage.data;
  const isLoading = firstPage.isLoading || (hasTail && tailPage.isLoading);
  const error = firstPage.error ?? (hasTail ? tailPage.error : null);
  const isFetching = firstPage.isFetching || (hasTail && tailPage.isFetching);
  const refetchFirstPage = firstPage.refetch;
  const refetchTailPage = tailPage.refetch;
  const refetch = useCallback(async () => {
    // Refetching the first page refreshes `messageCount`; when it grew, the
    // tail query key changes and fetches by itself. Otherwise refresh the tail.
    const first = await refetchFirstPage();
    if (hasTail && latestPageOffset(first?.data) === tailOffset) await refetchTailPage();
  }, [refetchFirstPage, refetchTailPage, hasTail, tailOffset]);

  const sendMessage = useApiMutation<unknown, { content: string }>(
    `/api/v1/messages/threads/${threadId ?? ''}/messages`,
    'POST'
  );

  const detail = parseThreadDetail(data);
  const messages = toUiMessages(detail, user?.id, {
    you: t('messages.authorYou'),
    participant: t('messages.authorFallback'),
  });
  const title = threadTitle(detail, participantNameProp ?? t('messages.threadTitleFallback'));

  const onRefresh = useCallback(async () => {
    await refetch();
  }, [refetch]);

  const handleSend = () => {
    const trimmed = draft.trim();
    if (!trimmed || !threadId || sendMessage.isPending) return;
    sendMessage.mutate(
      { content: trimmed },
      {
        onSuccess: () => {
          setDraft('');
          refetch();
        },
        onError: () => {
          // Surface the failure inline (see `sendMessage.isError` banner
          // below) and deliberately DO NOT clear `draft` — the user's message
          // stays in the composer so they can retry without retyping.
        },
      }
    );
  };

  return (
    <KeyboardAvoidingView
      style={s.container}
      behavior={Platform.OS === 'ios' ? 'padding' : undefined}
    >
      <View style={s.header}>
        {onBack && (
          <Pressable onPress={onBack} style={styles.backLink}>
            <Text style={styles.backLinkText}>← {t('messages.backToList')}</Text>
          </Pressable>
        )}
        <Text style={s.headerTitle}>{title}</Text>
      </View>

      <ScrollView style={s.scrollView} contentContainerStyle={styles.threadContent}>
        {isLoading || !threadId ? (
          <View style={s.emptyState}>
            <Text style={s.emptyTitle}>{t('common.loading')}</Text>
          </View>
        ) : error ? (
          <View style={s.emptyState}>
            <Text style={s.emptyIcon}>⚠️</Text>
            <Text style={s.emptyTitle}>{t('messages.threadLoadError')}</Text>
            <Pressable style={s.primaryButton} onPress={onRefresh}>
              <Text style={s.primaryButtonText}>{t('common.tryAgain')}</Text>
            </Pressable>
          </View>
        ) : messages.length === 0 ? (
          <View style={s.emptyState}>
            <Text style={s.emptyIcon}>💬</Text>
            <Text style={s.emptyTitle}>{t('messages.threadEmptyTitle')}</Text>
            <Text style={s.emptyText}>{t('messages.threadEmptyText')}</Text>
          </View>
        ) : (
          messages.map((message) => (
            <View
              key={message.id}
              style={[styles.bubble, message.fromMe ? styles.bubbleMine : styles.bubbleTheirs]}
            >
              {!message.fromMe && <Text style={styles.author}>{message.authorName}</Text>}
              <Text style={[styles.body, message.fromMe && styles.bodyMine]}>{message.body}</Text>
              <Text style={[styles.time, message.fromMe && styles.timeMine]}>
                {formatMessageTime(message.sentAt)}
              </Text>
            </View>
          ))
        )}
        {isFetching && !isLoading ? (
          <Text style={styles.syncing}>{t('messages.syncing')}</Text>
        ) : null}
        <View style={s.bottomSpacer} />
      </ScrollView>

      {sendMessage.isError ? (
        // Surface the failed send inline, above the composer, and keep the
        // drafted text intact (handleSend only clears `draft` on success) so
        // the user can retry without retyping. A localized, non-leaking
        // message per the QueryErrorBanner contract — never the raw
        // backend/error string.
        <QueryErrorBanner message={t('messages.threadSendError')} onRetry={handleSend} />
      ) : null}

      <View style={styles.composer}>
        <TextInput
          style={styles.composerInput}
          value={draft}
          onChangeText={setDraft}
          placeholder={t('messages.composerPlaceholder')}
          multiline
        />
        <Pressable
          onPress={handleSend}
          style={[
            styles.sendButton,
            (!draft.trim() || sendMessage.isPending) && styles.sendButtonDisabled,
          ]}
          disabled={!draft.trim() || sendMessage.isPending}
        >
          <Text style={styles.sendButtonText}>
            {sendMessage.isPending ? '…' : t('messages.send')}
          </Text>
        </Pressable>
      </View>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  backLink: { marginBottom: 8 },
  backLinkText: { color: colors.accent, fontSize: 14 },
  threadContent: { paddingBottom: 24 },
  syncing: { textAlign: 'center', color: colors.textMuted, fontSize: 12, marginTop: 8 },
  bubble: {
    padding: 12,
    borderRadius: 16,
    marginBottom: 10,
    maxWidth: '85%',
  },
  bubbleMine: { backgroundColor: colors.accent, alignSelf: 'flex-end' },
  bubbleTheirs: { backgroundColor: colors.surface, alignSelf: 'flex-start' },
  author: {
    fontSize: 12,
    fontWeight: '600',
    color: colors.textMuted,
    marginBottom: 4,
  },
  body: { fontSize: 15, color: colors.text },
  bodyMine: { color: colors.surface },
  time: {
    fontSize: 11,
    color: colors.textSubtle,
    marginTop: 4,
    alignSelf: 'flex-end',
  },
  timeMine: { color: colors.textOnAccentSoft },
  composer: {
    flexDirection: 'row',
    alignItems: 'flex-end',
    gap: 8,
    padding: 12,
    backgroundColor: colors.surface,
    borderTopWidth: 1,
    borderTopColor: colors.border,
  },
  composerInput: {
    flex: 1,
    backgroundColor: colors.surfaceMuted,
    borderRadius: 8,
    padding: 12,
    fontSize: 15,
    maxHeight: 120,
  },
  sendButton: {
    paddingHorizontal: 16,
    paddingVertical: 12,
    borderRadius: 8,
    backgroundColor: colors.accent,
  },
  sendButtonDisabled: { backgroundColor: colors.accentDisabled },
  sendButtonText: { color: colors.surface, fontWeight: '600' },
});

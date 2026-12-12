/**
 * Messaging Hooks
 *
 * React hooks for direct messaging, wiring @ppt/api-client to the
 * feature-level UI types (Epic 6, Story 6.5).
 */

import type {
  ListThreadsParams as ApiListThreadsParams,
  MessageWithSender,
  StartThreadRequest,
  ThreadDetailResponse,
  ThreadWithPreview,
} from '@ppt/api-client';
import {
  createMessagingApi,
  createMessagingHooks,
  createNeighborHooks,
  createNeighborsApi,
  getToken,
  messagingKeys,
} from '@ppt/api-client';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import { API_BASE_URL } from '../../../lib/apiBaseUrl';
import type {
  Message,
  MessageThread,
  PendingAttachment,
  RecipientOption,
  SendMessageRequest,
  ThreadWithMessages,
} from '../types';

// ---------------------------------------------------------------------------
// API client factories
// ---------------------------------------------------------------------------

// NOTE: `createMessagingApi` / `createNeighborsApi` bake the
// `Authorization: Bearer <token>` header into the returned client at
// construction time. Callers must re-create the client whenever the token
// rotates (the `useMemo` deps below are keyed on the token), otherwise a stale
// Bearer token is sent for the rest of the component's lifetime.
function getMessagingApi(accessToken: string | undefined) {
  return createMessagingApi({
    baseUrl: API_BASE_URL,
    accessToken,
  });
}

function getNeighborsApi(accessToken: string | undefined) {
  return createNeighborsApi({
    baseUrl: API_BASE_URL,
    accessToken,
  });
}

// ---------------------------------------------------------------------------
// Type adapters: API → UI
// ---------------------------------------------------------------------------

/**
 * Join a participant's first/last name into a display name.
 *
 * The `users` table has a single `name` column, so the API maps it onto
 * `firstName` and leaves `lastName` empty. Trim the join so a missing last
 * name doesn't leave a trailing space (e.g. `"Jane "`).
 */
function fullName(firstName: string, lastName: string): string {
  return `${firstName} ${lastName}`.trim();
}

/**
 * Map an API ThreadWithPreview to the feature-layer MessageThread type.
 */
export function mapApiThreadToUi(apiThread: ThreadWithPreview): MessageThread {
  const participants = apiThread.participants;
  const lastMsg = apiThread.lastMessage;
  // The last message's sender is one of the other participants (it isn't shown
  // when the message is from me). Resolve their name from the participant list
  // so group threads attribute the preview to the right person, not an
  // arbitrary "other" ([BIT-206]).
  const sender = lastMsg ? participants.find((p) => p.id === lastMsg.senderId) : undefined;

  return {
    id: apiThread.id,
    subject: undefined,
    participantCount: apiThread.participantIds.length,
    messageCount: 0, // not available in list view
    lastMessageAt: apiThread.lastMessage?.createdAt ?? undefined,
    lastMessagePreview: lastMsg?.content ?? undefined,
    lastMessageSenderId: lastMsg?.senderId ?? undefined,
    lastMessageSenderName:
      lastMsg && !lastMsg.isFromMe && sender
        ? fullName(sender.firstName, sender.lastName) || undefined
        : undefined,
    unreadCount: apiThread.unreadCount,
    createdAt: apiThread.createdAt,
    updatedAt: apiThread.updatedAt,
    participants: participants.map((p) => ({
      id: p.id,
      userId: p.id,
      userName: fullName(p.firstName, p.lastName),
      userAvatar: undefined,
      joinedAt: apiThread.createdAt,
      lastReadAt: undefined,
    })),
    isArchived: false,
  };
}

/**
 * Map an API MessageWithSender to the feature-layer Message type.
 */
export function mapApiMessageToUi(apiMsg: MessageWithSender): Message {
  return {
    id: apiMsg.id,
    threadId: apiMsg.threadId,
    senderId: apiMsg.sender.id,
    senderName: fullName(apiMsg.sender.firstName, apiMsg.sender.lastName),
    content: apiMsg.content,
    createdAt: apiMsg.createdAt,
    readBy: apiMsg.readAt ? [apiMsg.sender.id] : [],
  };
}

/**
 * Map an API ThreadDetailResponse to the feature-layer ThreadWithMessages type.
 */
export function mapApiThreadDetailToUi(detail: ThreadDetailResponse): ThreadWithMessages {
  const thread = detail.thread;
  const messages = detail.messages.map(mapApiMessageToUi);
  // The detail payload carries no per-user unread count, so derive it: an
  // inbound message (sender is one of the *other* participants — the API
  // excludes the caller from `participants`) that has not been read yet.
  // Hard-coding 0 here meant ThreadDetailPage never fired mark-as-read and
  // the inbox kept showing the thread as unread.
  const otherIds = new Set(detail.participants.map((p) => p.id));
  const unreadCount = detail.messages.filter(
    (m) => !m.isDeleted && !m.readAt && otherIds.has(m.sender.id)
  ).length;

  return {
    id: thread.id,
    subject: undefined,
    participantCount: thread.participantIds.length,
    messageCount: detail.messageCount,
    lastMessageAt: thread.lastMessageAt ?? undefined,
    unreadCount,
    createdAt: thread.createdAt,
    updatedAt: thread.updatedAt,
    participants: detail.participants.map((p) => ({
      id: p.id,
      userId: p.id,
      userName: fullName(p.firstName, p.lastName),
      userAvatar: undefined,
      joinedAt: thread.createdAt,
      lastReadAt: undefined,
    })),
    messages,
  };
}

// ---------------------------------------------------------------------------
// Hook factory
// ---------------------------------------------------------------------------

/**
 * Returns TanStack Query hooks for the messaging API.
 */
export function useMessagingApi() {
  const token = getToken() ?? undefined;
  const api = useMemo(() => getMessagingApi(token), [token]);
  return useMemo(() => createMessagingHooks(api), [api]);
}

/**
 * Hook to list threads (adapted to UI types).
 */
export function useThreads(params?: ApiListThreadsParams) {
  const hooks = useMessagingApi();
  const query = hooks.useThreads(params);
  return {
    ...query,
    threads: query.data?.threads.map(mapApiThreadToUi) ?? [],
    total: query.data?.total ?? 0,
  };
}

/**
 * Hook to get unread count.
 */
export function useUnreadCount() {
  const hooks = useMessagingApi();
  return hooks.useUnreadCount();
}

/**
 * Hook to get a single thread with messages (adapted to UI types).
 */
export function useThread(threadId: string, enabled = true) {
  const hooks = useMessagingApi();
  const query = hooks.useThread(threadId, undefined, enabled);
  return {
    ...query,
    thread: query.data ? mapApiThreadDetailToUi(query.data) : undefined,
  };
}

/**
 * Mutation to start a new thread.
 */
export function useStartThread() {
  const hooks = useMessagingApi();
  return hooks.useStartThread();
}

/**
 * Mutation to send a message in a thread.
 */
export function useSendMessage() {
  const hooks = useMessagingApi();
  return hooks.useSendMessage();
}

/** Query-key helper for a message's attachment list (UC-05.9). */
export const attachmentKeys = {
  list: (threadId: string, messageId: string) =>
    [...messagingKeys.all, 'attachments', threadId, messageId] as const,
};

/**
 * Upload one pending attachment's bytes to S3 and link it to a sent message.
 *
 * Per UC-05.9 the flow is: request a presigned PUT URL → upload the bytes
 * directly to storage → echo the returned `fileKey` back via `linkMessageAttachment`.
 */
async function uploadAndLinkAttachment(
  api: ReturnType<typeof getMessagingApi>,
  threadId: string,
  messageId: string,
  pending: PendingAttachment
): Promise<void> {
  const { file } = pending;
  const meta = { fileName: file.name, fileType: file.type, fileSize: file.size };

  const { url, fileKey } = await api.requestAttachmentUploadUrl(threadId, meta);

  const putResponse = await fetch(url, {
    method: 'PUT',
    headers: { 'Content-Type': file.type },
    body: file,
  });
  if (!putResponse.ok) {
    throw new Error(`Failed to upload attachment "${file.name}" (${putResponse.status})`);
  }

  await api.linkMessageAttachment(threadId, messageId, { fileKey, ...meta });
}

/**
 * Send a message and, if present, upload + link each attachment (UC-05.9).
 *
 * Extracted from the mutation so the multi-step ordering can be unit-tested
 * without React. The message is sent first to obtain its id, then attachments
 * are uploaded + linked sequentially so the first failure surfaces clearly.
 */
export async function performSendWithAttachments(
  api: ReturnType<typeof getMessagingApi>,
  threadId: string,
  data: SendMessageRequest
) {
  const sendResponse = await api.sendMessage(threadId, { content: data.content });
  const messageId = sendResponse.sentMessage.id;

  for (const pending of data.attachments ?? []) {
    await uploadAndLinkAttachment(api, threadId, messageId, pending);
  }

  return sendResponse;
}

/**
 * Mutation to send a message with optional attachments (UC-05.9).
 *
 * Orchestrates the multi-step flow: send the message, then for each attachment
 * upload the bytes to a presigned S3 URL and link the resulting object to the
 * newly-created message. Falls back to a plain send when there are no
 * attachments. Invalidates the thread detail + thread list on success so the
 * new message and its attachments render.
 */
export function useSendMessageWithAttachments() {
  const token = getToken() ?? undefined;
  const api = useMemo(() => getMessagingApi(token), [token]);
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ threadId, data }: { threadId: string; data: SendMessageRequest }) =>
      performSendWithAttachments(api, threadId, data),
    onSuccess: (_data, { threadId }) => {
      queryClient.invalidateQueries({ queryKey: messagingKeys.threadDetail(threadId) });
      queryClient.invalidateQueries({ queryKey: messagingKeys.threads() });
    },
  });
}

/**
 * Query the attachments linked to a message (UC-05.9).
 *
 * The message list endpoint does not embed attachments, so each rendered
 * message resolves its own attachments lazily. Results are cached by React
 * Query, so repeated renders of the same message do not refetch.
 */
export function useMessageAttachments(threadId: string, messageId: string, enabled = true) {
  const token = getToken() ?? undefined;
  const api = useMemo(() => getMessagingApi(token), [token]);

  return useQuery({
    queryKey: attachmentKeys.list(threadId, messageId),
    queryFn: () => api.listMessageAttachments(threadId, messageId),
    enabled: enabled && !!threadId && !!messageId,
    staleTime: 5 * 60 * 1000,
  });
}

/**
 * Returns a function that resolves a short-lived presigned download URL for an
 * attachment, used to trigger the actual download on click (UC-05.9).
 */
export function useAttachmentDownload() {
  const token = getToken() ?? undefined;
  const api = useMemo(() => getMessagingApi(token), [token]);

  return useMemo(
    () => (threadId: string, attachmentId: string) =>
      api.getAttachmentDownloadUrl(threadId, attachmentId),
    [api]
  );
}

/**
 * Mutation to mark a thread as read.
 */
export function useMarkThreadRead() {
  const hooks = useMessagingApi();
  return hooks.useMarkThreadRead();
}

/**
 * Mutation to delete (soft-delete) a message in a thread (UC-05.6).
 *
 * The generated messaging hooks factory does not expose a delete mutation, so
 * we build it here against the raw messaging API client (re-created when the
 * token rotates) and invalidate the affected thread + thread list on success.
 */
export function useDeleteMessage() {
  const token = getToken() ?? undefined;
  const api = useMemo(() => getMessagingApi(token), [token]);
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ threadId, messageId }: { threadId: string; messageId: string }) =>
      api.deleteMessage(threadId, messageId),
    onSuccess: (_data, { threadId }) => {
      queryClient.invalidateQueries({ queryKey: messagingKeys.threadDetail(threadId) });
      queryClient.invalidateQueries({ queryKey: messagingKeys.threads() });
    },
  });
}

/**
 * Mutation to delete a thread for the current user only (per-user soft hide;
 * BIT-182, UC-05.7). The shared thread and the other participant's copy are
 * untouched. Invalidation of the thread list is handled by the api-client hook.
 */
export function useDeleteThread() {
  const hooks = useMessagingApi();
  return hooks.useDeleteThread();
}

/**
 * Mutation to archive a thread for the current user only (BIT-182, UC-05.11).
 */
export function useArchiveThread() {
  const hooks = useMessagingApi();
  return hooks.useArchiveThread();
}

/**
 * Mutation to un-archive a thread for the current user only (BIT-182).
 */
export function useUnarchiveThread() {
  const hooks = useMessagingApi();
  return hooks.useUnarchiveThread();
}

// ---------------------------------------------------------------------------
// Recipients (for NewMessagePage) — sourced from neighbors API
// ---------------------------------------------------------------------------

/**
 * Hook to list potential message recipients from neighbors in the given building.
 * Falls back to empty list when buildingId is absent.
 */
export function useMessageRecipients(buildingId?: string): {
  recipients: RecipientOption[];
  isLoading: boolean;
} {
  const token = getToken() ?? undefined;
  const api = useMemo(() => getNeighborsApi(token), [token]);
  const hooks = useMemo(() => createNeighborHooks(api), [api]);
  const { data, isLoading } = hooks.useNeighbors(buildingId ?? '', !!buildingId);

  const recipients: RecipientOption[] = (data?.neighbors ?? [])
    .filter((n) => n.isVisible)
    .map((n) => ({
      id: n.userId,
      name: n.displayName,
      email: n.email ?? undefined,
    }));

  return { recipients, isLoading };
}

// ---------------------------------------------------------------------------
// Data adapters for mutation inputs
// ---------------------------------------------------------------------------

/**
 * Map feature-layer CreateThreadRequest to the API StartThreadRequest.
 *
 * Sends the full recipient set as `recipient_ids` so N-party group
 * conversations (UC-05.8 / [BIT-183]) reach the backend intact; a single
 * recipient is just an array of length one. The wire keys are snake_case to
 * match the backend contract ([BIT-206]).
 */
export function toStartThreadRequest(data: {
  recipientIds: string[];
  initialMessage: string;
}): StartThreadRequest {
  return {
    recipient_ids: data.recipientIds,
    initial_message: data.initialMessage,
  };
}

/**
 * Map feature-layer SendMessageRequest to the API SendMessageRequest.
 */
export function toApiSendMessageRequest(data: SendMessageRequest): { content: string } {
  return { content: data.content };
}

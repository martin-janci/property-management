/**
 * Library Exports
 *
 * Centralized exports for ppt-web lib utilities (Story 79.1).
 */

// API Client
export {
  type ApiClientConfig,
  type ApiError,
  type ApiErrorResponse,
  configureApiClient,
  getApiClient,
  getErrorMessage,
  isApiError,
  resetApiClient,
  type TokenGetter,
} from './api';
// Core API base URL — single source of truth (resolves from VITE_API_URL)
export { API_BASE_URL } from './apiBaseUrl';
// Error Handler (Story 79.3)
export { type DescribedError, describeError, errorStatusCode } from './describeError';
export {
  type ErrorResponse,
  formatValidationErrors,
  getFieldError,
  type ParsedApiError,
  parseApiError,
  type ValidationDetail,
} from './errorHandler';
// Active-locale resolution for Intl.* / toLocale* formatting
export { getActiveLocale } from './locale';
// Query Keys
export {
  type AnnouncementFilters,
  type DocumentFilters,
  type DocumentSearchFilters,
  type FaultFilters,
  type FormFilters,
  type FormSubmissionFilters,
  type MessageFilters,
  type NeighborFilters,
  type PaginationParams,
  type QueryKeys,
  queryKeys,
  type VoteFilters,
} from './queryKeys';
// WebSocket (Story 79.4)
export {
  buildWebSocketUrl,
  buildWsSubprotocols,
  type ConnectionState,
  type ConnectionStateHandler,
  createWebSocketService,
  type MessageHandler,
  parseServerMessage,
  type ServerWsEnvelope,
  type WebSocketEventType,
  type WebSocketMessage,
  WebSocketService,
  type WebSocketServiceConfig,
  WS_BEARER_SUBPROTOCOL_PREFIX,
  WS_NOTIFICATIONS_PATH,
  WS_PROTOCOL_VERSION,
} from './websocket';

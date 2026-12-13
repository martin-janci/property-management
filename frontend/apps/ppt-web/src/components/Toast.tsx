/**
 * Toast Notification Component.
 *
 * Provides an accessible toast notification system with support for:
 * - Multiple toast types (success, error, warning, info)
 * - Title and message fields
 * - Optional action buttons
 * - Configurable duration (0 = persistent)
 * - Copy button for error messages
 * - Maximum 3 visible toasts
 *
 * Uses aria-live for screen reader announcements.
 */

import type React from 'react';
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import { describeError } from '../lib/describeError';
import './Toast.css';

export type ToastType = 'success' | 'error' | 'info' | 'warning';

export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface Toast {
  id: string;
  type: ToastType;
  title: string;
  message?: string;
  /**
   * The thrown error. When set (and `message` is not), the toast shows a
   * translated message chosen by HTTP status and keeps the raw server text
   * only as a secondary detail line — instead of surfacing English server
   * messages such as "Only managers can create articles" or "HTTP 422".
   */
  error?: unknown;
  /** Secondary detail line (smaller, below the message). */
  detail?: string;
  duration?: number; // 0 = persistent
  action?: ToastAction;
}

interface ToastContextValue {
  showToast: (toast: Omit<Toast, 'id'>) => void;
  removeToast: (id: string) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

/**
 * Hook to access toast functionality.
 * Must be used within a ToastProvider.
 */
export function useToast(): ToastContextValue {
  const context = useContext(ToastContext);
  if (!context) {
    throw new Error('useToast must be used within a ToastProvider');
  }
  return context;
}

/**
 * Provider-tolerant variant of {@link useToast}.
 *
 * Returns the toast API when a `ToastProvider` is present (the app-level
 * provider in production — see `App.tsx`), or `null` otherwise, instead of
 * throwing. This lets a component wire real toast feedback while still
 * rendering in isolation under tests that intentionally mount it without a
 * provider (e.g. the RegistryPage auth-context regression suite). Prefer
 * {@link useToast} for components that always render under the provider.
 */
export function useToastOptional(): ToastContextValue | null {
  return useContext(ToastContext);
}

/**
 * Maximum number of toasts visible at once.
 * When exceeded, only the most recent toasts are shown.
 *
 * This is also the upper bound on the number of toasts kept in state: toasts
 * that scroll past the visible window are evicted rather than retained. A
 * retained-but-hidden toast has no rendered close button, and persistent
 * toasts (duration = 0, e.g. every error toast) carry no auto-dismiss timer —
 * so without this bound they could never leave the queue and would accumulate
 * for the lifetime of the session (a memory / DOM-state leak).
 */
const MAX_VISIBLE_TOASTS = 3;
const DEFAULT_SUCCESS_DURATION = 5000;
const DEFAULT_INFO_DURATION = 5000;
const DEFAULT_WARNING_DURATION = 7000;
/**
 * Error toasts are persistent (duration = 0) by design.
 * This ensures users see and acknowledge errors before dismissing them.
 * Users can still manually dismiss error toasts via the close button.
 */
const ERROR_DURATION = 0;

function getDefaultDuration(type: ToastType): number {
  switch (type) {
    case 'success':
      return DEFAULT_SUCCESS_DURATION;
    case 'info':
      return DEFAULT_INFO_DURATION;
    case 'warning':
      return DEFAULT_WARNING_DURATION;
    case 'error':
      return ERROR_DURATION;
    default:
      return DEFAULT_INFO_DURATION;
  }
}

interface ToastProviderProps {
  children: React.ReactNode;
}

/**
 * Toast provider component.
 * Wrap your app with this to enable toast notifications.
 */
export function ToastProvider({ children }: ToastProviderProps) {
  const { t } = useTranslation();
  const [toasts, setToasts] = useState<Toast[]>([]);
  // Track timeout IDs for cleanup on unmount (using ReturnType for browser compatibility)
  const timeoutRefs = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());

  // Clean up all timeouts on unmount
  useEffect(() => {
    return () => {
      for (const timeout of timeoutRefs.current.values()) {
        clearTimeout(timeout);
      }
      timeoutRefs.current.clear();
    };
  }, []);

  const removeToast = useCallback((id: string) => {
    // Clear the timeout when manually dismissed
    const timeoutId = timeoutRefs.current.get(id);
    if (timeoutId) {
      clearTimeout(timeoutId);
      timeoutRefs.current.delete(id);
    }
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const showToast = useCallback((toastInput: Omit<Toast, 'id'>) => {
    const id = `toast-${Date.now()}-${Math.random().toString(36).slice(2, 11)}`;
    const duration = toastInput.duration ?? getDefaultDuration(toastInput.type);

    const toast: Toast = {
      ...toastInput,
      id,
      duration,
    };

    setToasts((prev) => {
      const next = [...prev, toast];
      if (next.length <= MAX_VISIBLE_TOASTS) {
        return next;
      }
      // Bound the queue to the visible window. Evict the oldest overflow
      // toasts and clear any pending auto-dismiss timers they own so the
      // timeout map cannot leak either. (clearTimeout + Map.delete are
      // idempotent, so this stays safe under React StrictMode's double
      // invocation of state updaters.)
      const evicted = next.slice(0, next.length - MAX_VISIBLE_TOASTS);
      for (const old of evicted) {
        const evictedTimeoutId = timeoutRefs.current.get(old.id);
        if (evictedTimeoutId) {
          clearTimeout(evictedTimeoutId);
          timeoutRefs.current.delete(old.id);
        }
      }
      return next.slice(-MAX_VISIBLE_TOASTS);
    });

    // Only set auto-dismiss if duration > 0
    if (duration > 0) {
      const timeoutId = setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
        timeoutRefs.current.delete(id);
      }, duration);
      timeoutRefs.current.set(id, timeoutId);
    }
  }, []);

  // Render the toasts (the queue is already bounded to MAX_VISIBLE_TOASTS in
  // showToast, so this slice is defensive and normally a no-op). Only the most
  // recent toasts survive; older ones are evicted on insertion rather than
  // hidden-but-retained, which is what prevented persistent toasts from
  // leaking.
  const visibleToasts = toasts.slice(-MAX_VISIBLE_TOASTS);

  // Memoize the context value so consumers don't re-render on every provider
  // render. Both members are useCallback-stable, so the value is stable too.
  const contextValue = useMemo(() => ({ showToast, removeToast }), [showToast, removeToast]);

  return (
    <ToastContext.Provider value={contextValue}>
      {children}
      <div className="toast-container" role="region" aria-label={t('common.notifications')}>
        {visibleToasts.map((toast) => (
          <ToastItem key={toast.id} toast={toast} onDismiss={() => removeToast(toast.id)} />
        ))}
      </div>
    </ToastContext.Provider>
  );
}

ToastProvider.displayName = 'ToastProvider';

interface ToastItemProps {
  toast: Toast;
  onDismiss: () => void;
}

/**
 * Individual toast item component.
 */
function ToastItem({ toast, onDismiss }: ToastItemProps) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  // Surfaces a genuine copy failure (e.g. the execCommand fallback was
  // rejected) so the UI never shows a success state for a silent no-op.
  const [copyFailed, setCopyFailed] = useState(false);
  // Track the "copied" reset timer so it can be cleared on unmount; otherwise
  // a toast dismissed within the 2s window fires setState after unmount.
  const copiedTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Clear any pending "copied" reset timer when the toast unmounts.
  useEffect(() => {
    return () => {
      if (copiedTimeoutRef.current !== null) {
        clearTimeout(copiedTimeoutRef.current);
        copiedTimeoutRef.current = null;
      }
    };
  }, []);

  const described = toast.error !== undefined ? describeError(toast.error, t) : undefined;
  const message = toast.message || described?.message;
  const detail = toast.detail ?? described?.detail;

  const handleCopy = useCallback(async () => {
    const parts = [message, detail].filter(Boolean).join(' — ');
    const textToCopy = parts ? `${toast.title}: ${parts}` : toast.title;
    const scheduleReset = () => {
      if (copiedTimeoutRef.current !== null) {
        clearTimeout(copiedTimeoutRef.current);
      }
      copiedTimeoutRef.current = setTimeout(() => {
        copiedTimeoutRef.current = null;
        setCopied(false);
        setCopyFailed(false);
      }, 2000);
    };
    const markCopied = () => {
      setCopyFailed(false);
      setCopied(true);
      scheduleReset();
    };
    const markFailed = () => {
      setCopied(false);
      setCopyFailed(true);
      scheduleReset();
    };
    try {
      await navigator.clipboard.writeText(textToCopy);
      markCopied();
    } catch {
      // Fallback for older browsers that lack the async Clipboard API.
      const textArea = document.createElement('textarea');
      textArea.value = textToCopy;
      document.body.appendChild(textArea);
      textArea.select();
      // execCommand('copy') returns false — and can throw — when the copy is
      // rejected by the browser. Only report success on a genuine true result;
      // otherwise surface the failure instead of a misleading "Copied" state.
      let ok = false;
      try {
        ok = document.execCommand('copy');
      } catch {
        ok = false;
      }
      document.body.removeChild(textArea);
      if (ok) {
        markCopied();
      } else {
        markFailed();
      }
    }
  }, [toast.title, message, detail]);

  // Map severity to the ARIA-correct live region. error/warning are
  // time-sensitive and should interrupt (role="alert" ⇒ assertive);
  // success/info are non-interrupting feedback and must stay polite
  // (role="status" ⇒ polite) so they don't barge in on whatever the screen
  // reader is currently reading. role="alert" implies aria-live="assertive",
  // so a hardcoded role="alert" silently overrode the polite aria-live for
  // success/info — hence both attributes are derived together here.
  const assertive = toast.type === 'error' || toast.type === 'warning';
  const ariaRole = assertive ? 'alert' : 'status';
  const ariaLive = assertive ? 'assertive' : 'polite';
  const copiedLabel = t('common.copied');
  const copyLabel = t('common.copyErrorMessage');
  const copyFailedLabel = t('common.copyFailed');
  const copyButtonLabel = copied ? copiedLabel : copyFailed ? copyFailedLabel : copyLabel;
  const dismissLabel = t('common.dismissNotification');

  return (
    <output className={`toast toast--${toast.type}`} role={ariaRole} aria-live={ariaLive}>
      <div className="toast-icon">{getIcon(toast.type)}</div>
      <div className="toast-content">
        <div className="toast-title">{toast.title}</div>
        {message && <div className="toast-message">{message}</div>}
        {detail && <div className="toast-detail">{detail}</div>}
      </div>
      <div className="toast-actions">
        {toast.action && (
          <button type="button" className="toast-action-btn" onClick={toast.action.onClick}>
            {toast.action.label}
          </button>
        )}
        {toast.type === 'error' && (
          <button
            type="button"
            className={`toast-copy-btn${copyFailed ? ' toast-copy-btn--failed' : ''}`}
            onClick={handleCopy}
            aria-label={copyButtonLabel}
            title={copyButtonLabel}
          >
            {copied ? (
              <svg
                width="16"
                height="16"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
              >
                <polyline points="20 6 9 17 4 12" />
              </svg>
            ) : copyFailed ? (
              <svg
                width="16"
                height="16"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
              >
                <line x1="18" y1="6" x2="6" y2="18" />
                <line x1="6" y1="6" x2="18" y2="18" />
              </svg>
            ) : (
              <svg
                width="16"
                height="16"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
              >
                <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
                <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
              </svg>
            )}
          </button>
        )}
        <button type="button" className="toast-close" onClick={onDismiss} aria-label={dismissLabel}>
          <svg
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
          >
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      </div>
    </output>
  );
}

function getIcon(type: ToastType): React.ReactNode {
  switch (type) {
    case 'success':
      return (
        <svg
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
        >
          <circle cx="12" cy="12" r="10" />
          <polyline points="9 12 12 15 16 10" />
        </svg>
      );
    case 'error':
      return (
        <svg
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
        >
          <circle cx="12" cy="12" r="10" />
          <line x1="15" y1="9" x2="9" y2="15" />
          <line x1="9" y1="9" x2="15" y2="15" />
        </svg>
      );
    case 'warning':
      return (
        <svg
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
        >
          <path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
          <line x1="12" y1="9" x2="12" y2="13" />
          <line x1="12" y1="17" x2="12.01" y2="17" />
        </svg>
      );
    default:
      return (
        <svg
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
        >
          <circle cx="12" cy="12" r="10" />
          <line x1="12" y1="16" x2="12" y2="12" />
          <line x1="12" y1="8" x2="12.01" y2="8" />
        </svg>
      );
  }
}

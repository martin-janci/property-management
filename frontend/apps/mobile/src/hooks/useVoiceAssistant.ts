import { useEffect, useRef } from 'react';
import type { ParsedVoiceCommand, VoiceActionResult, VoiceAssistantConfig } from '../voice';
import { VoiceAssistant } from '../voice';

/**
 * Options for {@link useVoiceAssistant}.
 */
export interface UseVoiceAssistantOptions {
  /** Partial config forwarded to the {@link VoiceAssistant} constructor. */
  config?: Partial<VoiceAssistantConfig>;
  /**
   * Register the default Siri shortcuts (iOS) / Google App Actions (Android) on
   * mount. Defaults to `true`. Registration no-ops gracefully when the native
   * intents module is unavailable (jest, Expo Go, web).
   */
  registerShortcuts?: boolean;
  /** Optional observer invoked for every recognized command, before navigation. */
  onCommand?: (command: ParsedVoiceCommand, result: VoiceActionResult) => void;
}

/**
 * Imperative handle returned by {@link useVoiceAssistant} so a UI (e.g. a mic
 * button) can drive recognition and query availability. All methods delegate to
 * the stable underlying {@link VoiceAssistant} instance.
 */
export interface VoiceAssistantHandle {
  /** The stable controller for the hook's lifetime (state subscriptions, etc.). */
  assistant: VoiceAssistant;
  /** Begin listening for a voice command. */
  startListening: () => Promise<void>;
  /** Stop an in-progress listen. */
  stopListening: () => Promise<void>;
  /** Recover to `idle` after an error so the UI can offer a retry. */
  reset: () => Promise<void>;
  /** Whether native speech recognition is available on this device. */
  isAvailable: () => Promise<boolean>;
}

/**
 * Voice-assistant wiring (Epic 49 — Story 49.2).
 *
 * The {@link VoiceAssistant} module parses and "executes" voice commands into
 * {@link VoiceActionResult}s — each carrying a `navigation` target (an app
 * `Screen` name) plus optional `prefilledData` — but nothing in the app ever
 * consumed that output: the module was fully implemented yet unwired. This hook
 * is the missing glue, mirroring {@link useDeepLinkRouting}: it owns a single
 * assistant instance, routes every recognized command's navigation target to the
 * app's `handleNavigate`, and registers the OS-level voice shortcuts on mount.
 *
 * Behaviour:
 *  1. Subscribe to {@link VoiceAssistant.onCommand}. When a command executes
 *     successfully and yields a `navigation` target, forward it (with any
 *     `prefilledData` as params) to `onNavigate`. Failed / unknown commands
 *     (no navigation target) are ignored. Cleanup unsubscribes.
 *  2. Register the default Siri shortcuts / App Actions (unless disabled). This
 *     is fire-and-forget: a rejection must not surface as an unhandled promise.
 *
 * The assistant instance and the wiring effect are stable for the hook's
 * lifetime: `onNavigate` / `onCommand` are read through refs so a fresh callback
 * identity on re-render never re-subscribes or re-registers (avoids duplicate
 * handlers / repeated shortcut registration).
 *
 * @param onNavigate navigation callback — same shape App passes to
 *   {@link useDeepLinkRouting} (`handleNavigate`).
 * @param options optional config, shortcut-registration toggle, command observer.
 */
export function useVoiceAssistant(
  onNavigate: (screen: string, params?: Record<string, unknown>) => void,
  options: UseVoiceAssistantOptions = {}
): VoiceAssistantHandle {
  // Hold the latest callbacks in refs so the wiring effect can read the current
  // value without listing them as dependencies (keeps the effect stable).
  const onNavigateRef = useRef(onNavigate);
  onNavigateRef.current = onNavigate;

  const onCommandRef = useRef(options.onCommand);
  onCommandRef.current = options.onCommand;

  // A single assistant instance for the hook's lifetime.
  const assistantRef = useRef<VoiceAssistant | null>(null);
  if (assistantRef.current === null) {
    assistantRef.current = new VoiceAssistant(options.config);
  }
  const assistant = assistantRef.current;

  // Default true; a `false` opts out (e.g. tests, or screens that don't want to
  // touch system shortcut registration).
  const registerShortcuts = options.registerShortcuts !== false;

  useEffect(() => {
    const unsubscribe = assistant.onCommand((command, result) => {
      onCommandRef.current?.(command, result);

      // Only successful commands carry a navigation target; an unknown/failed
      // command yields `success: false` with no `navigation` and is ignored.
      if (result.success && result.navigation) {
        const params =
          result.prefilledData && Object.keys(result.prefilledData).length > 0
            ? { ...result.prefilledData }
            : undefined;
        onNavigateRef.current(result.navigation, params);
      }
    });

    if (registerShortcuts) {
      // Fire-and-forget: shortcut registration failing (or the native intents
      // module being absent) must never break app startup.
      assistant.registerDefaultShortcuts().catch((error) => {
        console.warn('[useVoiceAssistant] registerDefaultShortcuts() failed', error);
      });
    }

    return unsubscribe;
  }, [assistant, registerShortcuts]);

  return {
    assistant,
    startListening: () => assistant.startListening(),
    stopListening: () => assistant.stopListening(),
    reset: () => assistant.reset(),
    isAvailable: () => assistant.isAvailable(),
  };
}

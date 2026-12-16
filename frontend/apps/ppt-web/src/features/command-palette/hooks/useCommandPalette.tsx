/**
 * Command Palette Hook and Context
 * Epic 129: Command Palette
 */

import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useOptionalAuth } from '../../../contexts';
import { commandPaletteRecentKey, isLocalStorageAvailable } from '../../../lib/storage';
import type { Command, CommandPaletteContextValue } from '../types';

const MAX_RECENT_COMMANDS = 5;

const CommandPaletteContext = createContext<CommandPaletteContextValue | null>(null);

function loadRecentCommandIds(userId: string | null | undefined): string[] {
  if (!isLocalStorageAvailable()) return [];
  try {
    const stored = localStorage.getItem(commandPaletteRecentKey(userId));
    const parsed = stored ? JSON.parse(stored) : [];
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === 'string') : [];
  } catch {
    return [];
  }
}

export function CommandPaletteProvider({ children }: { children: ReactNode }) {
  // The recent-command list is scoped to the authenticated user: stored under a
  // per-user key and reloaded when the user changes, so one user's recents
  // never surface for another on a shared browser (cross-user leak fix).
  const userId = useOptionalAuth()?.user?.id ?? null;

  const [isOpen, setIsOpen] = useState(false);
  const [commands, setCommands] = useState<Command[]>([]);
  const [recentCommandIds, setRecentCommandIds] = useState<string[]>(() =>
    loadRecentCommandIds(userId)
  );

  // Mirror of the current list for synchronous reads inside event callbacks
  // (avoids impure side effects in state updaters).
  const recentCommandIdsRef = useRef<string[]>(recentCommandIds);

  // Reload the recent list whenever the authenticated user changes (login /
  // logout / user switch on a shared workstation).
  useEffect(() => {
    const loaded = loadRecentCommandIds(userId);
    recentCommandIdsRef.current = loaded;
    setRecentCommandIds(loaded);
  }, [userId]);

  // Register keyboard shortcut (Cmd/Ctrl + K)
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'k') {
        e.preventDefault();
        setIsOpen((prev) => !prev);
      }
      if (e.key === 'Escape' && isOpen) {
        e.preventDefault();
        setIsOpen(false);
      }
    };

    document.addEventListener('keydown', handleKeyDown);
    return () => document.removeEventListener('keydown', handleKeyDown);
  }, [isOpen]);

  const open = useCallback(() => setIsOpen(true), []);
  const close = useCallback(() => setIsOpen(false), []);
  const toggle = useCallback(() => setIsOpen((prev) => !prev), []);

  const registerCommand = useCallback((command: Command) => {
    setCommands((prev) => {
      const existing = prev.find((c) => c.id === command.id);
      if (existing) {
        return prev.map((c) => (c.id === command.id ? command : c));
      }
      return [...prev, command];
    });
  }, []);

  const unregisterCommand = useCallback((commandId: string) => {
    setCommands((prev) => prev.filter((c) => c.id !== commandId));
  }, []);

  const addToRecent = useCallback(
    (commandId: string) => {
      const filtered = recentCommandIdsRef.current.filter((id) => id !== commandId);
      const next = [commandId, ...filtered].slice(0, MAX_RECENT_COMMANDS);
      recentCommandIdsRef.current = next;
      setRecentCommandIds(next);
      // Write-through under the current user's key. Doing this here (rather than
      // in a reactive effect keyed on the list) guarantees a user switch never
      // persists the previous user's list under the new user's key.
      if (isLocalStorageAvailable()) {
        try {
          localStorage.setItem(commandPaletteRecentKey(userId), JSON.stringify(next));
        } catch {
          // Ignore storage errors
        }
      }
    },
    [userId]
  );

  const recentCommands = useMemo(() => {
    return recentCommandIds
      .map((id) => commands.find((c) => c.id === id))
      .filter((c): c is Command => c !== undefined && !c.hidden);
  }, [recentCommandIds, commands]);

  const value: CommandPaletteContextValue = useMemo(
    () => ({
      isOpen,
      open,
      close,
      toggle,
      registerCommand,
      unregisterCommand,
      commands: commands.filter((c) => !c.hidden),
      recentCommands,
      addToRecent,
    }),
    [
      isOpen,
      open,
      close,
      toggle,
      registerCommand,
      unregisterCommand,
      commands,
      recentCommands,
      addToRecent,
    ]
  );

  return <CommandPaletteContext.Provider value={value}>{children}</CommandPaletteContext.Provider>;
}

export function useCommandPalette(): CommandPaletteContextValue {
  const context = useContext(CommandPaletteContext);
  if (!context) {
    throw new Error('useCommandPalette must be used within CommandPaletteProvider');
  }
  return context;
}

/** Hook to register a command on mount and unregister on unmount */
export function useRegisterCommand(command: Command | null) {
  const { registerCommand, unregisterCommand } = useCommandPalette();

  useEffect(() => {
    if (command) {
      registerCommand(command);
      return () => unregisterCommand(command.id);
    }
  }, [command, registerCommand, unregisterCommand]);
}

/** Hook to register multiple commands */
export function useRegisterCommands(commands: Command[]) {
  const { registerCommand, unregisterCommand } = useCommandPalette();

  useEffect(() => {
    for (const command of commands) {
      registerCommand(command);
    }
    return () => {
      for (const command of commands) {
        unregisterCommand(command.id);
      }
    };
  }, [commands, registerCommand, unregisterCommand]);
}

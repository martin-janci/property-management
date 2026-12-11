/**
 * QR scan consumer — routes a scanned value to its in-app consumer.
 *
 * Code-review finding (code-review-mobile-rn-qrscan-no-consumer-no-camera):
 * the QR parsing pipeline (`parseQRCode` / `getQRCodeAction` in
 * `src/qrcode/QRCodeScanner.ts`) existed but nothing consumed its output —
 * a scanned value was parsed and then dropped on the floor. This module is
 * the missing consumer: it takes the raw decoded string, parses it, provides
 * scan feedback, persists it to history, and dispatches it to the right place
 * (in-app navigation, external-URL open, contact save, building access).
 *
 * It is a pure function with its side-effects injected so it can be unit
 * tested without mounting the RN tree (mirrors `deepLinkRouting` /
 * `backgroundNotifications` splits). The screen (`QRScannerScreen`) wires the
 * real navigation / Linking / Alert callbacks.
 */
import {
  type ContactQRData,
  type ExternalURLQRData,
  getQRCodeAction,
  type ParsedQRCode,
  parseDeepLink,
  parseQRCode,
  provideScanFeedback,
  saveScanToHistory,
} from '../../qrcode';
import { resolveDeepLinkTarget, type Screen } from '../../services/deepLinkRouting';

/**
 * Side-effects the consumer needs. All navigation / IO is injected so the
 * routing logic stays pure and testable.
 */
export interface ScanConsumerDeps {
  /** Navigate to an in-app screen (App's `handleNavigate`). */
  onNavigate: (screen: string, params?: Record<string, unknown>) => void;
  /** Open an external URL (after the caller has confirmed it with the user). */
  openExternalUrl: (url: string) => void | Promise<void>;
  /**
   * Present/persist a scanned contact (vCard). Optional; when absent the
   * payload is treated as `unhandled` (no success feedback, no history entry).
   */
  onSaveContact?: (contact: ContactQRData) => void;
  /**
   * Handle a building-access token. Optional; when absent the payload is
   * treated as `unhandled` (no success feedback, no history entry).
   */
  onBuildingAccess?: (data: BuildingAccess) => void;
  /** Haptic feedback hook — defaults to {@link provideScanFeedback}. Injectable for tests. */
  feedback?: (success: boolean) => void;
  /** History persistence — defaults to {@link saveScanToHistory}. Injectable for tests. */
  persist?: (qr: ParsedQRCode, action: string) => Promise<void>;
}

/** Narrow alias so the optional building-access dep stays strongly typed. */
type BuildingAccess = Extract<ParsedQRCode['data'], { type: 'building_access' }>;

/** What the consumer did with a scanned value. */
export type ScanOutcomeStatus =
  | 'navigated'
  | 'opened_url'
  | 'saved_contact'
  | 'building_access'
  | 'unhandled'
  | 'invalid';

export interface ScanOutcome {
  status: ScanOutcomeStatus;
  parsed: ParsedQRCode;
  /** Resolved in-app target for a `navigated` outcome. */
  target?: { screen: Screen; params?: Record<string, unknown> };
}

/**
 * Consume a raw scanned value: parse → feedback → persist → dispatch.
 *
 * - Invalid codes get an error buzz and are NOT persisted or dispatched.
 * - Deep links are routed through the shared `parseDeepLink` +
 *   `resolveDeepLinkTarget` so QR navigation matches tapped-deep-link
 *   navigation exactly (PascalCase screen names + domain param keys).
 * - `document` / `fault_report` / `vote` payloads use the navigation target
 *   `getQRCodeAction` already computes.
 * - External URLs are handed to `openExternalUrl` (the screen confirms first).
 */
export async function handleScannedValue(
  raw: string,
  deps: ScanConsumerDeps
): Promise<ScanOutcome> {
  const feedback = deps.feedback ?? provideScanFeedback;
  const persist = deps.persist ?? saveScanToHistory;

  const parsed = parseQRCode(raw);

  if (!parsed.isValid) {
    feedback(false);
    return { status: 'invalid', parsed };
  }

  const action = getQRCodeAction(parsed);
  const outcome = await dispatchScan(parsed, action, deps);

  // Feedback + history must reflect the REAL outcome. Only a genuinely-handled
  // payload earns the success buzz and a history entry. An `unhandled` payload
  // — an unknown type, an unresolved deep-link target, or an optional consumer
  // dep the screen never wired — must NOT masquerade as success: it gets the
  // error buzz and is dropped so the screen surfaces its "unrecognized code"
  // alert instead of silently swallowing it. (gh-issue-4033)
  if (outcome.status === 'unhandled') {
    feedback(false);
    return outcome;
  }

  feedback(true);
  await persist(parsed, action.action);
  return outcome;
}

/**
 * Dispatch a valid parsed payload to its consumer and report what happened.
 * Pure w.r.t. feedback/history — the caller applies those based on the status
 * so an un-wired consumer can't produce a false success.
 */
async function dispatchScan(
  parsed: ParsedQRCode,
  action: ReturnType<typeof getQRCodeAction>,
  deps: ScanConsumerDeps
): Promise<ScanOutcome> {
  switch (parsed.type) {
    case 'deep_link': {
      // Reuse the canonical deep-link router so QR navigation == tap
      // navigation (the qrcode `parseDeepLink` yields PascalCase screens and
      // domain param names the App screens expect).
      const target = resolveDeepLinkTarget(parseDeepLink(parsed.raw));
      if (target) {
        deps.onNavigate(target.screen, target.params);
        return { status: 'navigated', parsed, target };
      }
      return { status: 'unhandled', parsed };
    }

    case 'document':
    case 'fault_report':
    case 'vote': {
      if (action.navigation) {
        deps.onNavigate(action.navigation, action.params);
        return {
          status: 'navigated',
          parsed,
          target: { screen: action.navigation as Screen, params: action.params },
        };
      }
      return { status: 'unhandled', parsed };
    }

    case 'external_url': {
      await deps.openExternalUrl((parsed.data as ExternalURLQRData).url);
      return { status: 'opened_url', parsed };
    }

    case 'contact': {
      // No wired consumer → genuinely unhandled, not a silent success.
      if (!deps.onSaveContact) {
        return { status: 'unhandled', parsed };
      }
      deps.onSaveContact(parsed.data as ContactQRData);
      return { status: 'saved_contact', parsed };
    }

    case 'building_access': {
      // No wired consumer → genuinely unhandled, not a silent success.
      if (!deps.onBuildingAccess) {
        return { status: 'unhandled', parsed };
      }
      deps.onBuildingAccess(parsed.data as BuildingAccess);
      return { status: 'building_access', parsed };
    }

    default:
      return { status: 'unhandled', parsed };
  }
}

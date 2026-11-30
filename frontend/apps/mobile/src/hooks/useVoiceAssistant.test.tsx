// Wiring contract for `useVoiceAssistant` — the voice-assistant glue that was
// MISSING entirely (code-review-mobile-rn-voice-module-unwired). The voice
// module (`src/voice`) parsed and "executed" commands into
// `VoiceActionResult`s carrying a `navigation` target, but nothing in the app
// consumed that output: the module was implemented yet unwired. This hook is
// the bridge, so these assertions pin exactly what the wiring must do:
//
//  1. a recognized command routes its `navigation` target (+ prefilledData) to
//     `onNavigate`
//  2. an unknown/failed command (no navigation target) is ignored
//  3. a non-final recognition result does not navigate
//  4. the latest `onNavigate` is used after a re-render (ref, not stale closure)
//  5. the command subscription is torn down on cleanup
//
// NOTE: like `useDeepLinkRouting.test.tsx`, we intentionally do NOT import
// `@testing-library/react-native` (the repo has a `react-test-renderer`
// peer-dep mismatch that fails every test importing it). Instead we mock
// React's `useEffect` / `useRef` to run effects synchronously and persist refs
// across re-renders — enough to drive the hook's wiring without mounting the RN
// tree. The *real* `VoiceAssistant` is exercised: a recognition result is fed
// through `processRecognitionResult`, which parses + executes the command and
// notifies the hook's listener.

import { useVoiceAssistant } from './useVoiceAssistant';

// Minimal React hook emulation (mirrors useDeepLinkRouting.test.tsx).
type EffectCleanup = () => void;
const mockReactState = {
  cleanups: [] as EffectCleanup[],
  effectIndex: 0,
  effectDeps: [] as (readonly unknown[] | undefined)[],
  effectCleanupByIndex: [] as (EffectCleanup | undefined)[],
  refIndex: 0,
  refBoxes: [] as { current: unknown }[],
  depsChanged(prev: readonly unknown[] | undefined, next: readonly unknown[] | undefined): boolean {
    if (prev === undefined || next === undefined) {
      return true;
    }
    if (prev.length !== next.length) {
      return true;
    }
    return prev.some((value, i) => !Object.is(value, next[i]));
  },
  startRender(): void {
    this.effectIndex = 0;
    this.refIndex = 0;
  },
  reset(): void {
    this.cleanups.length = 0;
    this.effectDeps.length = 0;
    this.effectCleanupByIndex.length = 0;
    this.refBoxes.length = 0;
    this.startRender();
  },
};
const mockCleanups = mockReactState.cleanups;
const startRender = () => mockReactState.startRender();

jest.mock('react', () => ({
  useEffect: (effect: () => undefined | EffectCleanup, deps?: readonly unknown[]) => {
    const index = mockReactState.effectIndex++;
    if (mockReactState.depsChanged(mockReactState.effectDeps[index], deps)) {
      mockReactState.effectCleanupByIndex[index]?.();
      mockReactState.effectDeps[index] = deps;
      const cleanup = effect();
      mockReactState.effectCleanupByIndex[index] =
        typeof cleanup === 'function' ? cleanup : undefined;
      if (typeof cleanup === 'function') {
        mockReactState.cleanups.push(cleanup);
      }
    }
  },
  useRef: (initial: unknown) => {
    const index = mockReactState.refIndex++;
    if (mockReactState.refBoxes[index] === undefined) {
      mockReactState.refBoxes[index] = { current: initial };
    }
    return mockReactState.refBoxes[index];
  },
}));

// Haptics off so the test never depends on the native Vibration module; no
// shortcut registration so we don't exercise the Siri/App-Action native path.
const BASE_OPTS = { registerShortcuts: false, config: { hapticFeedback: false } } as const;

const finalResult = (transcript: string) => ({ transcript, confidence: 0.95, isFinal: true });

beforeEach(() => {
  mockReactState.reset();
});

describe('useVoiceAssistant', () => {
  it('routes a recognized command to onNavigate with prefilled params', () => {
    const onNavigate = jest.fn();
    const { assistant } = useVoiceAssistant(onNavigate, BASE_OPTS);

    assistant.processRecognitionResult(finalResult('report a fault in the garage'));

    expect(onNavigate).toHaveBeenCalledTimes(1);
    const [screen, params] = onNavigate.mock.calls[0];
    expect(screen).toBe('ReportFault');
    expect(params).toMatchObject({ location: 'garage' });
    expect(params).toHaveProperty('priority');
  });

  it('routes an announcements command with no params', () => {
    const onNavigate = jest.fn();
    const { assistant } = useVoiceAssistant(onNavigate, BASE_OPTS);

    assistant.processRecognitionResult(finalResult('show announcements'));

    expect(onNavigate).toHaveBeenCalledWith('Announcements', undefined);
  });

  it('ignores an unknown command (no navigation target)', () => {
    const onNavigate = jest.fn();
    const { assistant } = useVoiceAssistant(onNavigate, BASE_OPTS);

    assistant.processRecognitionResult(finalResult('what is the weather like today'));

    expect(onNavigate).not.toHaveBeenCalled();
  });

  it('does not navigate on a non-final recognition result', () => {
    const onNavigate = jest.fn();
    const { assistant } = useVoiceAssistant(onNavigate, BASE_OPTS);

    assistant.processRecognitionResult({
      transcript: 'open documents',
      confidence: 0.9,
      isFinal: false,
    });

    expect(onNavigate).not.toHaveBeenCalled();
  });

  it('invokes the optional onCommand observer for every recognized command', () => {
    const onNavigate = jest.fn();
    const onCommand = jest.fn();
    const { assistant } = useVoiceAssistant(onNavigate, { ...BASE_OPTS, onCommand });

    assistant.processRecognitionResult(finalResult('open voting'));

    expect(onCommand).toHaveBeenCalledTimes(1);
    const [command, result] = onCommand.mock.calls[0];
    expect(command.intent).toBe('cast_vote');
    expect(result.navigation).toBe('Voting');
  });

  it('uses the latest onNavigate after a re-render (no stale closure)', () => {
    const first = jest.fn();
    const { assistant } = useVoiceAssistant(first, BASE_OPTS);

    startRender();
    const second = jest.fn();
    useVoiceAssistant(second, BASE_OPTS);

    assistant.processRecognitionResult(finalResult('open documents'));

    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith('Documents', expect.any(Object));
  });

  it('keeps one stable assistant instance across re-renders', () => {
    const { assistant: a1 } = useVoiceAssistant(jest.fn(), BASE_OPTS);
    startRender();
    const { assistant: a2 } = useVoiceAssistant(jest.fn(), BASE_OPTS);
    expect(a1).toBe(a2);
  });

  it('stops routing commands once the wiring effect is cleaned up', () => {
    const onNavigate = jest.fn();
    const { assistant } = useVoiceAssistant(onNavigate, BASE_OPTS);

    // Simulate unmount: run the effect cleanups React would invoke.
    for (const cleanup of mockCleanups) {
      cleanup();
    }

    assistant.processRecognitionResult(finalResult('show announcements'));

    expect(onNavigate).not.toHaveBeenCalled();
  });

  it('registers default shortcuts by default without throwing', () => {
    const onNavigate = jest.fn();
    // registerShortcuts defaults to true; the native intents module is absent in
    // jest so registration resolves to a no-op and must not throw.
    expect(() =>
      useVoiceAssistant(onNavigate, { config: { hapticFeedback: false } })
    ).not.toThrow();
  });
});

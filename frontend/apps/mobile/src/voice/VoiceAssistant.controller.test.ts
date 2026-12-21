/**
 * VoiceAssistant — controller behaviour tests
 * (code-review-mobile-rn-voice-module-no-tests).
 *
 * `VoiceAssistant` is the stateful controller that sits between the native
 * speech recogniser and the app: it owns a small state machine, fans recognition
 * results out to subscribers, and turns final transcripts into executed
 * commands (parse -> execute -> notify). Only its error-recovery edge was
 * previously tested (`VoiceAssistant.recovery.test.ts`); the day-to-day
 * contract — result processing, the subscription lifecycle, and the
 * availability / stop guards — had no coverage.
 *
 * In the jest runtime the native modules are absent (`NativeModules.PPTSpeech`
 * etc. resolve to `null`), which is the real "no recogniser" path. Tests that
 * must not touch the native `Vibration` module construct the controller with
 * `hapticFeedback: false`; the one test that asserts haptics spies on
 * `Vibration.vibrate` directly.
 */
import { Vibration } from 'react-native';
import type { VoiceAssistantState, VoiceRecognitionResult } from './types';
import { VoiceAssistant } from './VoiceAssistant';

const noHaptics = { hapticFeedback: false } as const;
const finalResult = (transcript: string): VoiceRecognitionResult => ({
  transcript,
  confidence: 0.95,
  isFinal: true,
});

describe('VoiceAssistant — initial state & availability', () => {
  it('starts idle', () => {
    expect(new VoiceAssistant(noHaptics).getState()).toBe('idle');
  });

  it('reports unavailable when the native speech module is absent', async () => {
    // No PPTSpeech native module exists under jest, so availability is false and
    // the probe must resolve (not reject) to false.
    await expect(new VoiceAssistant(noHaptics).isAvailable()).resolves.toBe(false);
  });
});

describe('VoiceAssistant.processRecognitionResult', () => {
  it('returns null and does not execute a command for a non-final result', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const onCommand = jest.fn();
    assistant.onCommand(onCommand);

    const result = assistant.processRecognitionResult({
      transcript: 'open settings',
      confidence: 0.5,
      isFinal: false,
    });

    expect(result).toBeNull();
    expect(onCommand).not.toHaveBeenCalled();
    // A non-final (interim) result must not move the state machine off idle.
    expect(assistant.getState()).toBe('idle');
  });

  it('notifies recognition-result listeners for BOTH interim and final results', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const seen: Array<{ transcript: string; isFinal: boolean }> = [];
    assistant.onRecognitionResult((r) =>
      seen.push({ transcript: r.transcript, isFinal: r.isFinal })
    );

    assistant.processRecognitionResult({ transcript: 'open', confidence: 0.3, isFinal: false });
    assistant.processRecognitionResult(finalResult('open settings'));

    expect(seen).toEqual([
      { transcript: 'open', isFinal: false },
      { transcript: 'open settings', isFinal: true },
    ]);
  });

  it('parses + executes a final transcript and returns the action result', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const result = assistant.processRecognitionResult(finalResult('open settings'));

    expect(result).not.toBeNull();
    expect(result?.success).toBe(true);
    expect(result?.navigation).toBe('Settings');
  });

  it('notifies command listeners with the parsed command and its result', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const onCommand = jest.fn();
    assistant.onCommand(onCommand);

    assistant.processRecognitionResult(finalResult('open voting'));

    expect(onCommand).toHaveBeenCalledTimes(1);
    const [command, result] = onCommand.mock.calls[0];
    expect(command.intent).toBe('cast_vote');
    expect(command.transcript).toBe('open voting');
    expect(result.navigation).toBe('Voting');
  });

  it('transitions through processing and back to idle for a final result', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const states: VoiceAssistantState[] = [];
    assistant.onStateChange((s) => states.push(s));

    assistant.processRecognitionResult(finalResult('open settings'));

    expect(states).toEqual(['processing', 'idle']);
    expect(assistant.getState()).toBe('idle');
  });

  it('still returns a (failed) result and settles idle for an unrecognised command', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const result = assistant.processRecognitionResult(finalResult('play some music'));

    expect(result?.success).toBe(false);
    expect(result?.navigation).toBeUndefined();
    expect(assistant.getState()).toBe('idle');
  });
});

describe('VoiceAssistant — haptic feedback', () => {
  // A fresh, call-cleared spy per test. `spyOn` can hand back the same
  // underlying mock when the property is already spied, so `mockClear()` is what
  // actually guarantees a zeroed call history here — not `restoreAllMocks`.
  let vibrate: jest.SpyInstance;
  beforeEach(() => {
    vibrate = jest.spyOn(Vibration, 'vibrate').mockImplementation(() => undefined);
    vibrate.mockClear();
  });
  afterEach(() => jest.restoreAllMocks());

  it('pulses the vibrator on a processed command when haptics are enabled', () => {
    new VoiceAssistant({ hapticFeedback: true }).processRecognitionResult(
      finalResult('open settings')
    );
    expect(vibrate).toHaveBeenCalled();
  });

  it('does not vibrate when haptics are disabled', () => {
    new VoiceAssistant(noHaptics).processRecognitionResult(finalResult('open settings'));
    expect(vibrate).not.toHaveBeenCalled();
  });

  it('honours a hapticFeedback flag flipped on via updateConfig', () => {
    const assistant = new VoiceAssistant(noHaptics);
    assistant.updateConfig({ hapticFeedback: true });
    assistant.processRecognitionResult(finalResult('open settings'));
    expect(vibrate).toHaveBeenCalled();
  });
});

describe('VoiceAssistant — subscription lifecycle', () => {
  it('stops delivering state changes after the returned unsubscribe runs', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const states: VoiceAssistantState[] = [];
    const unsubscribe = assistant.onStateChange((s) => states.push(s));

    assistant.processRecognitionResult(finalResult('open settings'));
    expect(states.length).toBeGreaterThan(0);

    const countAfterFirst = states.length;
    unsubscribe();
    assistant.processRecognitionResult(finalResult('show announcements'));

    expect(states.length).toBe(countAfterFirst);
  });

  it('stops delivering recognition results after unsubscribe', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const onResult = jest.fn();
    const unsubscribe = assistant.onRecognitionResult(onResult);

    assistant.processRecognitionResult(finalResult('open settings'));
    expect(onResult).toHaveBeenCalledTimes(1);

    unsubscribe();
    assistant.processRecognitionResult(finalResult('show announcements'));
    expect(onResult).toHaveBeenCalledTimes(1);
  });

  it('stops delivering command notifications after unsubscribe', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const onCommand = jest.fn();
    const unsubscribe = assistant.onCommand(onCommand);

    assistant.processRecognitionResult(finalResult('open settings'));
    expect(onCommand).toHaveBeenCalledTimes(1);

    unsubscribe();
    assistant.processRecognitionResult(finalResult('show announcements'));
    expect(onCommand).toHaveBeenCalledTimes(1);
  });

  it('supports multiple independent state subscribers', () => {
    const assistant = new VoiceAssistant(noHaptics);
    const a = jest.fn();
    const b = jest.fn();
    assistant.onStateChange(a);
    assistant.onStateChange(b);

    assistant.processRecognitionResult(finalResult('open settings'));

    expect(a).toHaveBeenCalled();
    expect(b).toHaveBeenCalled();
  });
});

describe('VoiceAssistant.stopListening', () => {
  it('is a no-op (resolves, no state change) when not currently listening', async () => {
    const assistant = new VoiceAssistant(noHaptics);
    const states: VoiceAssistantState[] = [];
    assistant.onStateChange((s) => states.push(s));

    await expect(assistant.stopListening()).resolves.toBeUndefined();

    expect(assistant.getState()).toBe('idle');
    expect(states).toEqual([]);
  });
});

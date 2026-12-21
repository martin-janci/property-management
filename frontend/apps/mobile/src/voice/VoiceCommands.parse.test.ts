/**
 * VoiceCommands — intent-recognition & action contract tests
 * (code-review-mobile-rn-voice-module-no-tests).
 *
 * The voice module's core is a pure NLU layer: `parseVoiceCommand` turns a raw
 * speech transcript into a `{ intent, confidence, params }` structure, and
 * `executeVoiceCommand` maps that intent onto an app navigation action with
 * pre-filled form data. Both were shipped without direct coverage — the only
 * existing suites were narrow regressions (i18n of the spoken confirmation
 * strings, and the controller's error-recovery path). Nothing pinned the actual
 * parsing/intent/param-extraction behaviour or the navigation/pre-fill contract
 * the rest of the app depends on.
 *
 * These tests lock that behaviour against the *current* implementation. They
 * deliberately assert the STRUCTURED output (intent, extracted params,
 * navigation target, prefilledData, success flag) rather than the localized
 * `confirmationMessage` strings, which are already covered by
 * `VoiceCommands.i18n.test.ts`. The i18next singleton is left uninitialised
 * here: `i18n.t` then returns the key unchanged, which is harmless because no
 * assertion below inspects a confirmation/error message body.
 */
import type { VoiceIntent } from './types';
import {
  executeVoiceCommand,
  formatCommandForDisplay,
  getSuggestedCommands,
  parseVoiceCommand,
} from './VoiceCommands';

describe('parseVoiceCommand — intent recognition', () => {
  it.each<[string, VoiceIntent]>([
    ['report a fault', 'report_fault'],
    ['there is a problem in the lobby', 'report_fault'],
    ['something is broken', 'report_fault'],
    ['show announcements', 'view_announcements'],
    ['any announcements', 'view_announcements'],
    ['open voting', 'cast_vote'],
    ['cast my vote', 'cast_vote'],
    ['any active votes', 'cast_vote'],
    ['open documents', 'view_documents'],
    ['search documents', 'view_documents'],
    ['check notifications', 'check_notifications'],
    ['any updates', 'check_notifications'],
    ['open the dashboard', 'view_dashboard'],
    ['go home', 'view_dashboard'],
    ['open settings', 'open_settings'],
    ['preferences', 'open_settings'],
  ])('maps %j to intent %s', (transcript, intent) => {
    expect(parseVoiceCommand(transcript).intent).toBe(intent);
  });

  it.each(['', '   ', 'hello there general', 'what is the weather today', 'play some music'])(
    'returns the unknown intent with zero confidence for unmatched transcript %j',
    (transcript) => {
      const parsed = parseVoiceCommand(transcript);
      expect(parsed.intent).toBe('unknown');
      expect(parsed.confidence).toBe(0);
      expect(parsed.params).toEqual({});
    }
  );

  it('preserves the original (un-normalised) transcript on the result', () => {
    const parsed = parseVoiceCommand('  Open SETTINGS  ');
    expect(parsed.transcript).toBe('  Open SETTINGS  ');
    // ...while still matching case-insensitively and tolerating surrounding/inner whitespace.
    expect(parsed.intent).toBe('open_settings');
  });

  it('normalises case and collapsed whitespace before matching', () => {
    expect(parseVoiceCommand('OPEN   SETTINGS').intent).toBe('open_settings');
  });
});

describe('parseVoiceCommand — confidence scoring', () => {
  it('scores a full, start-anchored match at the maximum (1)', () => {
    expect(parseVoiceCommand('open settings').confidence).toBe(1);
    expect(parseVoiceCommand('show announcements').confidence).toBe(1);
  });

  it('keeps confidence within the [0, 1] range', () => {
    for (const t of ['report a fault, this is important', 'could you please open settings now']) {
      const c = parseVoiceCommand(t).confidence;
      expect(c).toBeGreaterThan(0);
      expect(c).toBeLessThanOrEqual(1);
    }
  });

  it('ranks a tight full match above the same intent buried mid-sentence', () => {
    const tight = parseVoiceCommand('open settings').confidence;
    const buried = parseVoiceCommand('could you please open settings for me now').confidence;
    expect(tight).toBeGreaterThan(buried);
  });

  it('picks the highest-confidence intent when more than one pattern could match', () => {
    // "show ... dashboard" matches view_dashboard; the leading "show" alone must
    // not mis-route to view_announcements / cast_vote.
    expect(parseVoiceCommand('show me the dashboard').intent).toBe('view_dashboard');
  });
});

describe('parseVoiceCommand — parameter extraction', () => {
  it('extracts fault category, location and priority together', () => {
    const { intent, params } = parseVoiceCommand(
      'report a fault, the elevator in the basement is broken, urgent'
    );
    expect(intent).toBe('report_fault');
    expect(params.faultCategory).toBe('elevator');
    expect(params.location).toBe('basement');
    expect(params.priority).toBe('urgent');
  });

  it.each<[string, string]>([
    ['report a fault, this is urgent', 'urgent'],
    ['report a fault, emergency in the garage', 'urgent'],
    ['report a fault high priority', 'high'],
    ['report a fault low priority water leak', 'low'],
    ['report a fault, this is important', 'medium'],
  ])('maps priority wording in %j to %s', (transcript, priority) => {
    expect(parseVoiceCommand(transcript).params.priority).toBe(priority);
  });

  it('extracts a multi-word location up to a stop word', () => {
    const { params } = parseVoiceCommand('there is a problem in the main lobby please');
    expect(params.location).toBe('main lobby');
  });

  it('extracts a vote target for "vote on <x>"', () => {
    expect(parseVoiceCommand('vote on renovation').params.voteId).toBe('renovation');
  });

  it('extracts a document search query', () => {
    const { intent, params } = parseVoiceCommand('search documents for lease');
    expect(intent).toBe('view_documents');
    expect(params.query).toContain('lease');
  });

  it('leaves params empty when no optional detail is spoken', () => {
    expect(parseVoiceCommand('report a fault').params).toEqual({});
  });
});

describe('executeVoiceCommand — navigation & pre-fill contract', () => {
  const parseAndRun = (transcript: string) => executeVoiceCommand(parseVoiceCommand(transcript));

  it.each<[string, string]>([
    ['report a fault', 'ReportFault'],
    ['show announcements', 'Announcements'],
    ['open voting', 'Voting'],
    ['open documents', 'Documents'],
    ['check notifications', 'Dashboard'],
    ['go home', 'Dashboard'],
    ['open settings', 'Settings'],
  ])('routes %j to the %s screen with success=true', (transcript, navigation) => {
    const result = parseAndRun(transcript);
    expect(result.success).toBe(true);
    expect(result.navigation).toBe(navigation);
  });

  it('pre-fills the fault form with extracted category/location/priority', () => {
    const result = parseAndRun('report a fault, elevator in the basement, urgent');
    expect(result.prefilledData).toEqual({
      category: 'elevator',
      location: 'basement',
      priority: 'urgent',
    });
  });

  it('defaults missing fault pre-fill fields (priority -> medium, others empty)', () => {
    const result = parseAndRun('report a fault');
    expect(result.prefilledData).toEqual({ category: '', location: '', priority: 'medium' });
  });

  it('attaches a voteId to the voting navigation when one is spoken', () => {
    const result = parseAndRun('vote on renovation');
    expect(result.navigation).toBe('Voting');
    expect(result.prefilledData).toEqual({ voteId: 'renovation' });
  });

  it('omits vote pre-fill data when no target is spoken', () => {
    const result = parseAndRun('open voting');
    expect(result.prefilledData).toBeUndefined();
  });

  it('fails an unknown command with no navigation and an error (not success) message', () => {
    const result = executeVoiceCommand(parseVoiceCommand('play some music'));
    expect(result.success).toBe(false);
    expect(result.navigation).toBeUndefined();
    // Carries an error message (localized via i18n) and no success confirmation.
    // The localized body itself is asserted in VoiceCommands.i18n.test.ts; here
    // we only pin the shape of the failure result.
    expect(result).toHaveProperty('errorMessage');
    expect(result.confirmationMessage).toBeUndefined();
  });
});

describe('getSuggestedCommands', () => {
  const suggestions = getSuggestedCommands();

  it('returns a non-empty list of {phrase, description} entries', () => {
    expect(suggestions.length).toBeGreaterThan(0);
    for (const s of suggestions) {
      expect(typeof s.phrase).toBe('string');
      expect(s.phrase.length).toBeGreaterThan(0);
      expect(typeof s.description).toBe('string');
      expect(s.description.length).toBeGreaterThan(0);
    }
  });

  it('includes the headline "Report a fault" suggestion that actually parses', () => {
    const reportFault = suggestions.find((s) => s.phrase === 'Report a fault');
    expect(reportFault).toBeDefined();
    expect(parseVoiceCommand(reportFault!.phrase).intent).toBe('report_fault');
  });
});

describe('formatCommandForDisplay', () => {
  it('renders a human label and the confidence as a rounded percentage', () => {
    expect(
      formatCommandForDisplay({
        intent: 'report_fault',
        confidence: 0.823,
        params: {},
        transcript: '',
      })
    ).toBe('Report Fault (82% confident)');
  });

  it('labels the unknown intent and 0% confidence', () => {
    expect(
      formatCommandForDisplay({ intent: 'unknown', confidence: 0, params: {}, transcript: '' })
    ).toBe('Unknown (0% confident)');
  });

  it('has a display label for every intent variant', () => {
    const intents: VoiceIntent[] = [
      'report_fault',
      'view_announcements',
      'cast_vote',
      'view_documents',
      'check_notifications',
      'view_dashboard',
      'open_settings',
      'unknown',
    ];
    for (const intent of intents) {
      const label = formatCommandForDisplay({ intent, confidence: 1, params: {}, transcript: '' });
      // Each intent must resolve to a real label, never the raw enum token.
      expect(label).not.toContain(intent);
      expect(label).toMatch(/\(100% confident\)$/);
    }
  });
});

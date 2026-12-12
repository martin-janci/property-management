/**
 * scanConsumer — unit tests.
 *
 * Regression guard for the code-review finding
 * (code-review-mobile-rn-qrscan-no-consumer-no-camera): the QR parsing
 * pipeline had no consumer, so a scanned value was parsed and then dropped.
 * `handleScannedValue` is that consumer; these tests pin that it dispatches
 * each QR kind to the right place, feeds back + persists on success, and does
 * NOT dispatch/persist an invalid code.
 *
 * `feedback` and `persist` are injected so the defaults (Vibration /
 * AsyncStorage) stay out of the unit under test.
 *
 * The `optional-consumer-dep contract` block (gh-issue-4033 / #4062) is
 * data-driven over EVERY payload type that is dispatched only when an optional
 * consumer dep is wired: with the dep present the scan succeeds, with it absent
 * it must be reported `unhandled` (error buzz, no persist) — never a silent
 * false success. A compile-time registry + a runtime classification check force
 * the NEXT new payload type (the NFC credential issuance flow is next) to be
 * categorised, so it cannot slip through un-contracted.
 */
import type { ContactQRData, QRCodeType } from '../../qrcode';
import { handleScannedValue, type ScanConsumerDeps, type ScanOutcomeStatus } from './scanConsumer';

/**
 * Consumer deps whose ABSENCE must turn a payload into `unhandled` — the
 * optional consumer hooks a screen may not wire. Derived from the public
 * {@link ScanConsumerDeps} shape so a newly-added optional consumer is picked
 * up automatically. `feedback` / `persist` are optional too but have library
 * defaults, so they are not consumer deps and are excluded.
 */
type OptionalConsumerDep = Exclude<
  {
    [K in keyof ScanConsumerDeps]-?: undefined extends ScanConsumerDeps[K] ? K : never;
  }[keyof ScanConsumerDeps],
  'feedback' | 'persist'
>;

// The external-URL branch of the parser logs via `console.warn` under `__DEV__`
// (jest-expo sets it true). Silence it so the suite output stays clean while
// still exercising that path — mirrors QRCodeScanner.test.ts.
let warnSpy: jest.SpyInstance;
beforeEach(() => {
  warnSpy = jest.spyOn(console, 'warn').mockImplementation(() => undefined);
});
afterEach(() => {
  warnSpy.mockRestore();
});

function makeDeps() {
  return {
    onNavigate: jest.fn(),
    openExternalUrl: jest.fn().mockResolvedValue(undefined),
    onSaveContact: jest.fn(),
    onBuildingAccess: jest.fn(),
    feedback: jest.fn(),
    persist: jest.fn().mockResolvedValue(undefined),
  };
}

describe('handleScannedValue — navigation dispatch', () => {
  it('routes a ppt:// deep link to the resolved in-app detail screen', async () => {
    const deps = makeDeps();
    const outcome = await handleScannedValue('ppt://faults/123', deps);

    expect(outcome.status).toBe('navigated');
    expect(outcome.target).toEqual({ screen: 'FaultDetail', params: { faultId: '123' } });
    expect(deps.onNavigate).toHaveBeenCalledWith('FaultDetail', { faultId: '123' });
    // success path: positive feedback + persisted to history
    expect(deps.feedback).toHaveBeenCalledWith(true);
    expect(deps.persist).toHaveBeenCalledTimes(1);
  });

  it('routes a document JSON payload to the Documents screen', async () => {
    const deps = makeDeps();
    const payload = JSON.stringify({
      ppt: true,
      type: 'document',
      documentId: 'doc-7',
      documentType: 'pdf',
    });

    const outcome = await handleScannedValue(payload, deps);

    expect(outcome.status).toBe('navigated');
    expect(deps.onNavigate).toHaveBeenCalledWith('Documents', { documentId: 'doc-7' });
  });
});

describe('handleScannedValue — non-navigation dispatch', () => {
  it('hands an external URL to openExternalUrl (never auto-opens)', async () => {
    const deps = makeDeps();
    const outcome = await handleScannedValue('https://example.com/page', deps);

    expect(outcome.status).toBe('opened_url');
    expect(deps.openExternalUrl).toHaveBeenCalledWith('https://example.com/page');
    expect(deps.onNavigate).not.toHaveBeenCalled();
  });

  it('hands a vCard to onSaveContact', async () => {
    const deps = makeDeps();
    const vcard = 'BEGIN:VCARD\nFN:Jane Doe\nTEL:+421900000000\nEND:VCARD';

    const outcome = await handleScannedValue(vcard, deps);

    expect(outcome.status).toBe('saved_contact');
    expect(deps.onSaveContact).toHaveBeenCalledTimes(1);
    const contact = deps.onSaveContact.mock.calls[0][0] as ContactQRData;
    expect(contact.name).toBe('Jane Doe');
  });

  it('hands a building_access payload to onBuildingAccess', async () => {
    const deps = makeDeps();
    const payload = JSON.stringify({
      ppt: true,
      type: 'building_access',
      buildingId: 'b1',
      accessPoint: 'Main gate',
      accessLevel: 'guest',
    });

    const outcome = await handleScannedValue(payload, deps);

    expect(outcome.status).toBe('building_access');
    expect(deps.onBuildingAccess).toHaveBeenCalledTimes(1);
    // success path: positive feedback + persisted to history
    expect(deps.feedback).toHaveBeenCalledWith(true);
    expect(deps.persist).toHaveBeenCalledTimes(1);
  });
});

describe('handleScannedValue — optional-consumer-dep contract (gh-issue-4033, generalises #4062)', () => {
  // Compile-time registry of EVERY QR payload type the parser can emit. A
  // `Record<QRCodeType, …>` object literal fails to type-check unless it lists
  // every variant (and nothing extra), so adding a new payload type — the NFC
  // credential issuance flow is next — forces an entry here, which the runtime
  // "classified" test below then forces you to categorise.
  const QR_TYPE_REGISTRY: Record<QRCodeType, true> = {
    deep_link: true,
    building_access: true,
    document: true,
    fault_report: true,
    vote: true,
    contact: true,
    external_url: true,
    unknown: true,
  };
  const ALL_QR_TYPES = Object.keys(QR_TYPE_REGISTRY) as QRCodeType[];

  // Single source of truth for payload types that are dispatched ONLY when an
  // optional consumer dep is wired. With the dep present the scan yields
  // `successStatus`; with it absent it MUST be reported `unhandled` (error
  // buzz, no persist) rather than a silent false success. Add a row the moment
  // a new payload type gains an optional consumer dep.
  const OPTIONAL_DEP_CONTRACT = [
    {
      qrType: 'contact',
      dep: 'onSaveContact',
      successStatus: 'saved_contact',
      label: 'vCard contact',
      raw: 'BEGIN:VCARD\nFN:Jane Doe\nTEL:+421900000000\nEND:VCARD',
    },
    {
      qrType: 'building_access',
      dep: 'onBuildingAccess',
      successStatus: 'building_access',
      label: 'building_access token',
      raw: JSON.stringify({
        ppt: true,
        type: 'building_access',
        buildingId: 'b1',
        accessPoint: 'Main gate',
        accessLevel: 'guest',
      }),
    },
  ] as const satisfies readonly {
    qrType: QRCodeType;
    dep: OptionalConsumerDep;
    successStatus: ScanOutcomeStatus;
    label: string;
    raw: string;
  }[];

  // Payload types that are always handled (required dep, or resolved
  // internally) and so are never gated behind an optional consumer. A new
  // payload type must land in EITHER a contract row above OR this list — the
  // classification test fails otherwise, so nothing can silently false-succeed.
  const NON_OPTIONAL_TYPES: readonly QRCodeType[] = [
    'deep_link',
    'document',
    'fault_report',
    'vote',
    'external_url',
    'unknown',
  ];

  const contractedTypes = OPTIONAL_DEP_CONTRACT.map((c) => c.qrType);

  it('classifies every QRCodeType as optional-gated or always-handled (no silent gap)', () => {
    const classified = new Set<QRCodeType>([...contractedTypes, ...NON_OPTIONAL_TYPES]);
    const unclassified = ALL_QR_TYPES.filter((t) => !classified.has(t));
    expect(unclassified).toEqual([]);
    // A payload type must not be BOTH optional-gated and always-handled.
    const both = contractedTypes.filter((t) => NON_OPTIONAL_TYPES.includes(t));
    expect(both).toEqual([]);
  });

  describe.each(OPTIONAL_DEP_CONTRACT)(
    'payload gated behind optional dep "$dep" ($label)',
    ({ dep, raw, successStatus }) => {
      it(`dispatches to ${dep} and succeeds when the dep is wired`, async () => {
        const deps = makeDeps();

        const outcome = await handleScannedValue(raw, deps);

        // Proves the payload genuinely routes to this optional dep, so the
        // "absent" case below is a real contract check and not an
        // invalid-payload false pass.
        expect(outcome.status).toBe(successStatus);
        expect(deps[dep]).toHaveBeenCalledTimes(1);
        expect(deps.feedback).toHaveBeenCalledWith(true);
        expect(deps.persist).toHaveBeenCalledTimes(1);
      });

      it('reports unhandled (error buzz, no persist) when the dep is absent', async () => {
        const deps = makeDeps();
        // Simulate a screen that never wired this optional consumer.
        (deps as Record<string, unknown>)[dep] = undefined;

        const outcome = await handleScannedValue(raw, deps);

        expect(outcome.status).toBe('unhandled');
        expect(deps.feedback).not.toHaveBeenCalledWith(true);
        expect(deps.feedback).toHaveBeenCalledWith(false);
        expect(deps.persist).not.toHaveBeenCalled();
      });
    }
  );
});

describe('handleScannedValue — invalid input', () => {
  it('buzzes failure and does not dispatch or persist an unrecognized code', async () => {
    const deps = makeDeps();
    const outcome = await handleScannedValue('   not a known qr payload   ', deps);

    expect(outcome.status).toBe('invalid');
    expect(deps.feedback).toHaveBeenCalledWith(false);
    expect(deps.persist).not.toHaveBeenCalled();
    expect(deps.onNavigate).not.toHaveBeenCalled();
    expect(deps.openExternalUrl).not.toHaveBeenCalled();
  });
});

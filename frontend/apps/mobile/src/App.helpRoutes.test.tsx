/**
 * App shell routing for the Help / Feedback / Tutorial / Widget-settings
 * screens (gap round 36: unreachable UI).
 *
 * HelpCenterScreen, FeedbackScreen and WidgetSettingsScreen existed but had no
 * `case` in App's screen switch, so `onNavigate('HelpCenter' | 'Feedback' |
 * 'TutorialDetail')` and the `settings` / `settings/widgets` deep links all
 * fell through to the Dashboard. This suite pins the routes and the Profile
 * screen entry points that make them reachable.
 *
 * Harness mirrors App.moreMenuPersonMonths.i18n.test.tsx.
 */

import { act, render } from '@testing-library/react-native';
import type React from 'react';

let capturedNavigate: ((screen: string, params?: Record<string, unknown>) => void) | undefined;
let profileProps: Record<string, (() => void) | undefined> = {};
const captureProfile = (props: Record<string, (() => void) | undefined>) => {
  profileProps = props;
};
const capture = (onNavigate?: (screen: string, params?: Record<string, unknown>) => void) => {
  capturedNavigate = onNavigate;
};

// ── Auth context — always authenticated so the protected switch renders ──────
jest.mock('./contexts', () => ({
  AuthProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  useAuth: () => ({ isLoading: false, isAuthenticated: true }),
}));

// ── Offline / push / deep-link hooks ─────────────────────────────────────────
jest.mock('./hooks', () => ({
  useOfflineSupport: () => ({
    isConnected: true,
    queuedActionsCount: 0,
    isSyncing: false,
    syncProgress: null,
    processQueue: jest.fn(),
    permanentFailures: [],
    clearPermanentFailures: jest.fn(),
  }),
  usePushNotifications: () => ({ registerForPushNotifications: jest.fn() }),
  useDeepLinkRouting: jest.fn(),
  useVoiceAssistant: jest.fn(),
}));

// ── Sync UI components ────────────────────────────────────────────────────────
jest.mock('./components/sync', () => ({
  OfflineBanner: () => null,
  SyncProgressToast: () => null,
  SyncStatusBadge: () => null,
}));

// ── Screens — mock the barrel. DashboardScreen captures `onNavigate`. ─────────
jest.mock('./screens', () => {
  const { Text: RNText } = require('react-native');
  return {
    AuthFlow: () => null,
    TwoFactorScreen: () => null,
    DashboardScreen: ({
      onNavigate,
    }: {
      onNavigate?: (screen: string, params?: Record<string, unknown>) => void;
    }) => {
      capture(onNavigate);
      return <RNText>dashboard</RNText>;
    },
    AnnouncementsScreen: () => null,
    AnnouncementDetailScreen: () => null,
    ArticleDetailScreen: () => null,
    BuildingDetailScreen: () => null,
    BuildingsScreen: () => null,
    DocumentDetailScreen: () => null,
    DocumentPermissionsScreen: () => null,
    DocumentPreviewScreen: () => null,
    DocumentsScreen: () => null,
    DocumentUploadScreen: () => null,
    FaultDetailScreen: () => null,
    FaultsListScreen: () => null,
    FormsScreen: () => null,
    LeaseDetailScreen: () => null,
    LeaseSignatureScreen: () => null,
    LeasesScreen: () => null,
    MessagesScreen: () => null,
    NewMessageScreen: () => null,
    MeterDetailScreen: () => null,
    MeterReadingScreen: () => null,
    MetersScreen: () => null,
    NeighborsScreen: () => null,
    NewsScreen: () => null,
    NotificationsScreen: () => null,
    OutageDetailScreen: () => null,
    OutagesScreen: () => null,
    PersonMonthsScreen: () => null,
    ProfileScreen: (props: Record<string, (() => void) | undefined>) => {
      captureProfile(props);
      return <RNText>profile</RNText>;
    },
    HelpCenterScreen: () => <RNText>help-center</RNText>,
    FeedbackScreen: () => <RNText>feedback</RNText>,
    TutorialDetailScreen: ({ tutorialId }: { tutorialId?: string }) => (
      <RNText>{`tutorial:${tutorialId}`}</RNText>
    ),
    ReportFaultScreen: () => null,
    ThreadDetailScreen: () => null,
    VoteDetailScreen: () => null,
    VotingScreen: () => null,
    WidgetSettingsScreen: () => <RNText>widget-settings</RNText>,
  };
});

// ── Expo / query client ──────────────────────────────────────────────────────
jest.mock('expo-status-bar', () => ({ StatusBar: () => null }));
jest.mock('expo-constants', () => ({
  default: { expoConfig: { extra: { apiUrl: 'http://localhost:8080' } } },
}));
jest.mock('@tanstack/react-query', () => ({
  QueryClient: jest.fn(() => ({})),
  QueryClientProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

// Import after mocks are wired.
// eslint-disable-next-line import/first
import App from './App';

async function navigate(screen: string, params?: Record<string, unknown>) {
  if (!capturedNavigate) {
    throw new Error('onNavigate was never captured — DashboardScreen did not render');
  }
  await act(() => {
    capturedNavigate!(screen, params);
  });
}

describe('App routes for help / feedback / tutorial / widget settings', () => {
  beforeEach(() => {
    capturedNavigate = undefined;
    profileProps = {};
    jest.clearAllMocks();
  });

  it.each([
    ['HelpCenter', 'help-center'],
    ['Feedback', 'feedback'],
    ['WidgetSettings', 'widget-settings'],
    ['Settings', 'profile'],
  ])('renders the %s route instead of falling back to the Dashboard', async (route, marker) => {
    const { getByText, queryByText } = await render(<App />);
    await navigate(route);
    expect(getByText(marker)).toBeTruthy();
    expect(queryByText('dashboard')).toBeNull();
  });

  it('passes the tutorialId param to TutorialDetail', async () => {
    const { getByText } = await render(<App />);
    await navigate('TutorialDetail', { tutorialId: 'tutorial-voting' });
    expect(getByText('tutorial:tutorial-voting')).toBeTruthy();
  });

  it('wires the Profile screen entry points to help, feedback and widget settings', async () => {
    const { getByText } = await render(<App />);
    await navigate('Profile');
    expect(getByText('profile')).toBeTruthy();

    await act(() => {
      profileProps.onHelpPress?.();
    });
    expect(getByText('help-center')).toBeTruthy();

    await navigate('Profile');
    await act(() => {
      profileProps.onFeedbackPress?.();
    });
    expect(getByText('feedback')).toBeTruthy();

    await navigate('Profile');
    await act(() => {
      profileProps.onWidgetSettingsPress?.();
    });
    expect(getByText('widget-settings')).toBeTruthy();
  });
});

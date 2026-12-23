import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { StatusBar } from 'expo-status-bar';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Alert, StyleSheet, Text, View } from 'react-native';
import { ErrorBoundary, MoreMenu, NavButton } from './components';
import { OfflineBanner, SyncProgressToast, SyncStatusBadge } from './components/sync';
import { getApiBaseUrl } from './config/api';
import { AuthProvider, useAuth } from './contexts';
import {
  useDeepLinkRouting,
  useOfflineSupport,
  usePushNotifications,
  useVoiceAssistant,
} from './hooks';
import { resolveAuthGate } from './navigation/authGate';
import { colors } from './screens/shared/screenStyles';
import type { Screen } from './services/deepLinkRouting';
import './i18n'; // Initialize i18n
import {
  AnnouncementDetailScreen,
  AnnouncementsScreen,
  ArticleDetailScreen,
  AuthFlow,
  BuildingDetailScreen,
  BuildingsScreen,
  ChangePasswordScreen,
  DashboardScreen,
  DocumentDetailScreen,
  DocumentPermissionsScreen,
  DocumentPreviewScreen,
  DocumentsScreen,
  DocumentUploadScreen,
  FaultDetailScreen,
  FaultsListScreen,
  FeedbackScreen,
  FormsScreen,
  HelpCenterScreen,
  LeaseDetailScreen,
  LeaseSignatureScreen,
  LeasesScreen,
  MessagesScreen,
  MeterDetailScreen,
  MeterReadingScreen,
  MetersScreen,
  NeighborsScreen,
  NewMessageScreen,
  NewsScreen,
  NotificationsScreen,
  OutageDetailScreen,
  OutagesScreen,
  PersonMonthsScreen,
  ProfileScreen,
  QRScannerScreen,
  ReportFaultScreen,
  ThreadDetailScreen,
  TutorialDetailScreen,
  TwoFactorScreen,
  VoteDetailScreen,
  VotingScreen,
  WidgetSettingsScreen,
} from './screens';

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 1000 * 60 * 5, // 5 minutes
      gcTime: 1000 * 60 * 30, // 30 minutes (formerly cacheTime)
      retry: 3,
    },
  },
});

// Single source of truth: `extra.API_BASE_URL` via `config/api.ts`. The old
// `extra.apiUrl` key is never set by app.config.ts, so auth requests always
// fell back to localhost — unreachable on a device / release build.
const API_BASE_URL = getApiBaseUrl();

function MainApp() {
  const { t } = useTranslation();
  const { isAuthenticated, isLoading, user } = useAuth();
  const {
    isConnected,
    queuedActionsCount,
    isSyncing,
    syncProgress,
    processQueue,
    permanentFailures,
    clearPermanentFailures,
  } = useOfflineSupport();
  const { registerForPushNotifications } = usePushNotifications();
  const [showSyncToast, setShowSyncToast] = useState(false);

  // Register this device's push token with the backend once authenticated.
  // Without this the registration hook was never invoked, so no device ever
  // received pushes. Errors are surfaced inside the hook and ignored here —
  // a missing push token must not block the app. Keyed on `isAuthenticated`
  // only: `registerForPushNotifications` is re-created each render, so adding
  // it to the deps would re-register on every render.
  // biome-ignore lint/correctness/useExhaustiveDependencies: register once per auth transition; the callback is intentionally excluded
  useEffect(() => {
    if (isAuthenticated) {
      void registerForPushNotifications();
    }
  }, [isAuthenticated]);

  // Show sync toast when sync progress starts
  const handleRetrySync = useCallback(() => {
    processQueue();
  }, [processQueue]);

  // Surface permanently-dropped offline actions to the user. A queued request
  // that fails with a permanent 4xx is removed from the queue (it can never win
  // on retry); previously that drop was silent, so offline-created content could
  // vanish with no signal. The hook exposes those drops as state so the alert
  // fires no matter which path triggered the flush (including the NetInfo
  // auto-sync listener). Acknowledge by clearing so it shows once per batch.
  useEffect(() => {
    if (permanentFailures.length === 0) {
      return;
    }
    Alert.alert(
      t('sync.droppedTitle'),
      t('sync.droppedMessage', { count: permanentFailures.length }),
      [{ text: t('common.ok'), onPress: clearPermanentFailures }],
      { onDismiss: clearPermanentFailures }
    );
  }, [permanentFailures, clearPermanentFailures, t]);

  // Show toast when sync is in progress
  const isSyncingWithProgress = isSyncing && syncProgress !== null;
  const [currentScreen, setCurrentScreen] = useState<Screen>('Dashboard');
  const [screenParams, setScreenParams] = useState<Record<string, unknown> | undefined>(undefined);

  const handleNavigate = useCallback((screen: string, params?: Record<string, unknown>) => {
    setCurrentScreen(screen as Screen);
    setScreenParams(params);
  }, []);

  // gap-85-3: route incoming deep links (custom scheme + universal/App Links).
  // Wiring lives in `useDeepLinkRouting`: it handles the cold-start initial
  // URL, runtime `url` events, and the auth gate that queues auth-required
  // links until the user is authenticated.
  useDeepLinkRouting(handleNavigate, isAuthenticated, user?.id ?? null);

  // Epic 49 / Story 49.2: wire the voice assistant into the app. The voice
  // module was fully implemented but unwired — recognized commands' navigation
  // targets went nowhere. This routes them through `handleNavigate` (same
  // callback the deep-link glue uses) and registers the OS-level voice
  // shortcuts (Siri / Google App Actions), both no-oping gracefully when the
  // native speech / intents modules are unavailable.
  useVoiceAssistant(handleNavigate);

  // Navigation auth guard (AC-5): pick the top-level view from auth state.
  // `auth` replaces every protected route with the login flow, i.e. it
  // redirects unauthenticated users away from protected screens.
  const gate = resolveAuthGate({ isLoading, isAuthenticated });

  if (gate === 'loading') {
    return (
      <View style={styles.loadingContainer}>
        <Text style={styles.loadingText}>{t('common.loading')}</Text>
      </View>
    );
  }

  if (gate === 'auth') {
    return <AuthFlow />;
  }

  const renderScreen = () => {
    switch (currentScreen) {
      case 'Dashboard':
        return <DashboardScreen onNavigate={handleNavigate} />;
      case 'Faults':
        return <FaultsListScreen onNavigate={handleNavigate} />;
      case 'FaultDetail':
        return (
          <FaultDetailScreen
            faultId={screenParams?.faultId as string | undefined}
            onBack={() => handleNavigate('Faults')}
          />
        );
      case 'ReportFault':
        return (
          <ReportFaultScreen
            onSuccess={() => handleNavigate('Faults')}
            onCancel={() => handleNavigate('Faults')}
          />
        );
      case 'Announcements':
        return <AnnouncementsScreen onNavigate={handleNavigate} />;
      case 'AnnouncementDetail': {
        const announcementId = screenParams?.announcementId as string | undefined;
        if (!announcementId) {
          handleNavigate('Announcements');
          return null;
        }
        return (
          <AnnouncementDetailScreen
            announcementId={announcementId}
            onBack={() => handleNavigate('Announcements')}
          />
        );
      }
      case 'Voting':
        return <VotingScreen onNavigate={handleNavigate} />;
      case 'VoteDetail':
        return (
          <VoteDetailScreen
            voteId={screenParams?.voteId as string | undefined}
            onBack={() => handleNavigate('Voting')}
          />
        );
      case 'Documents':
        return <DocumentsScreen onNavigate={handleNavigate} />;
      case 'DocumentDetail':
        return (
          <DocumentDetailScreen
            documentId={screenParams?.documentId as string | undefined}
            onBack={() => handleNavigate('Documents')}
          />
        );
      case 'DocumentPreview':
        return screenParams?.document ? (
          <DocumentPreviewScreen
            document={
              screenParams.document as Parameters<typeof DocumentPreviewScreen>[0]['document']
            }
            onBack={() => handleNavigate('Documents')}
          />
        ) : (
          <DocumentsScreen onNavigate={handleNavigate} />
        );
      case 'DocumentUpload':
        return (
          <DocumentUploadScreen
            onSuccess={() => handleNavigate('Documents')}
            onCancel={() => handleNavigate('Documents')}
          />
        );
      case 'DocumentPermissions':
        return (
          <DocumentPermissionsScreen
            documentId={(screenParams?.documentId as string | undefined) ?? ''}
            onBack={() => handleNavigate('Documents')}
          />
        );
      case 'MeterReading':
        return (
          <MeterReadingScreen
            meterId={screenParams?.meterId as string | undefined}
            onSuccess={() => handleNavigate('Meters')}
            onCancel={() => handleNavigate('Meters')}
          />
        );
      case 'Meters':
        return <MetersScreen onNavigate={handleNavigate} />;
      case 'MeterDetail':
        return (
          <MeterDetailScreen
            meterId={screenParams?.meterId as string | undefined}
            onBack={() => handleNavigate('Meters')}
            onNavigate={handleNavigate}
          />
        );
      // `Settings` (deep link `settings`, voice "open settings") has no
      // dedicated screen; the Profile screen hosts the account settings rows.
      case 'Profile':
      case 'Settings':
        return (
          <ProfileScreen
            onChangePasswordPress={() => handleNavigate('ChangePassword')}
            onTwoFactorPress={() => handleNavigate('TwoFactor')}
            onWidgetSettingsPress={() => handleNavigate('WidgetSettings')}
            onHelpPress={() => handleNavigate('HelpCenter')}
            onFeedbackPress={() => handleNavigate('Feedback')}
          />
        );
      case 'WidgetSettings':
        return <WidgetSettingsScreen onNavigate={handleNavigate} />;
      case 'HelpCenter':
        return <HelpCenterScreen onNavigate={handleNavigate} />;
      case 'Feedback':
        return <FeedbackScreen onNavigate={handleNavigate} />;
      case 'TutorialDetail':
        return (
          <TutorialDetailScreen
            tutorialId={screenParams?.tutorialId as string | undefined}
            onBack={() => handleNavigate('HelpCenter')}
          />
        );
      case 'ChangePassword':
        return <ChangePasswordScreen onDonePress={() => handleNavigate('Profile')} />;
      case 'TwoFactor':
        return <TwoFactorScreen onDonePress={() => handleNavigate('Profile')} />;
      case 'Messages':
        return <MessagesScreen onNavigate={handleNavigate} />;
      case 'NewMessage':
        return (
          <NewMessageScreen
            onCancel={() => handleNavigate('Messages')}
            onSent={(threadId) =>
              threadId ? handleNavigate('ThreadDetail', { threadId }) : handleNavigate('Messages')
            }
          />
        );
      case 'ThreadDetail':
        return (
          <ThreadDetailScreen
            threadId={screenParams?.threadId as string | undefined}
            onBack={() => handleNavigate('Messages')}
          />
        );
      case 'Neighbors':
        return <NeighborsScreen onNavigate={handleNavigate} />;
      case 'Notifications':
        return <NotificationsScreen onNavigate={handleNavigate} />;
      case 'PersonMonths':
        return <PersonMonthsScreen onNavigate={handleNavigate} />;
      case 'Outages':
        return <OutagesScreen onNavigate={handleNavigate} />;
      case 'OutageDetail':
        return (
          <OutageDetailScreen
            outageId={screenParams?.outageId as string | undefined}
            onBack={() => handleNavigate('Outages')}
          />
        );
      case 'News':
        return <NewsScreen onNavigate={handleNavigate} />;
      case 'ArticleDetail':
        return (
          <ArticleDetailScreen
            articleId={screenParams?.articleId as string | undefined}
            onBack={() => handleNavigate('News')}
          />
        );
      case 'Forms':
        return <FormsScreen onNavigate={handleNavigate} />;
      case 'Buildings':
        return <BuildingsScreen onNavigate={handleNavigate} />;
      case 'BuildingDetail':
        return (
          <BuildingDetailScreen
            buildingId={screenParams?.buildingId as string | undefined}
            onBack={() => handleNavigate('Buildings')}
          />
        );
      case 'Leases':
        return <LeasesScreen onNavigate={handleNavigate} />;
      case 'LeaseDetail':
        return (
          <LeaseDetailScreen
            leaseId={screenParams?.leaseId as string | undefined}
            onBack={() => handleNavigate('Leases')}
            onNavigate={handleNavigate}
          />
        );
      case 'LeaseSignature':
        return (
          <LeaseSignatureScreen
            esignatureId={screenParams?.esignatureId as string | undefined}
            onBack={() => handleNavigate('LeaseDetail')}
          />
        );
      case 'Scanner':
        return (
          <QRScannerScreen onNavigate={handleNavigate} onBack={() => handleNavigate('More')} />
        );
      case 'More':
        return <MoreMenu onNavigate={handleNavigate} />;
      default:
        return <DashboardScreen onNavigate={handleNavigate} />;
    }
  };

  return (
    <View style={styles.container}>
      {/* Offline banner with sync status */}
      <OfflineBanner
        isConnected={isConnected}
        queuedActionsCount={queuedActionsCount}
        isSyncing={isSyncing}
      />

      {/* Main content */}
      <View style={styles.content}>{renderScreen()}</View>

      {/* Bottom navigation */}
      <View style={styles.bottomNav}>
        <NavButton
          icon="🏠"
          label={t('tabs.home')}
          isActive={currentScreen === 'Dashboard'}
          onPress={() => handleNavigate('Dashboard')}
          syncBadge={
            queuedActionsCount > 0 ? (
              <SyncStatusBadge count={queuedActionsCount} size="small" isSyncing={isSyncing} />
            ) : undefined
          }
        />
        <NavButton
          icon="🔧"
          label={t('tabs.faults')}
          isActive={
            currentScreen === 'Faults' ||
            currentScreen === 'ReportFault' ||
            currentScreen === 'FaultDetail'
          }
          onPress={() => handleNavigate('Faults')}
        />
        <NavButton
          icon="📢"
          label={t('tabs.news')}
          isActive={currentScreen === 'Announcements'}
          onPress={() => handleNavigate('Announcements')}
        />
        <NavButton
          icon="🗳️"
          label={t('tabs.vote')}
          isActive={currentScreen === 'Voting' || currentScreen === 'VoteDetail'}
          onPress={() => handleNavigate('Voting')}
        />
        <NavButton
          icon="📄"
          label={t('tabs.docs')}
          isActive={
            currentScreen === 'Documents' ||
            currentScreen === 'DocumentDetail' ||
            currentScreen === 'DocumentPreview' ||
            currentScreen === 'DocumentPermissions'
          }
          onPress={() => handleNavigate('Documents')}
        />
        <NavButton
          icon="⋯"
          label={t('tabs.more')}
          isActive={
            currentScreen === 'More' ||
            currentScreen === 'Messages' ||
            currentScreen === 'ThreadDetail' ||
            currentScreen === 'Neighbors' ||
            currentScreen === 'Notifications' ||
            currentScreen === 'PersonMonths' ||
            currentScreen === 'Outages' ||
            currentScreen === 'OutageDetail' ||
            currentScreen === 'News' ||
            currentScreen === 'ArticleDetail' ||
            currentScreen === 'Forms' ||
            currentScreen === 'Buildings' ||
            currentScreen === 'Leases' ||
            currentScreen === 'LeaseDetail' ||
            currentScreen === 'LeaseSignature' ||
            currentScreen === 'Meters' ||
            currentScreen === 'MeterDetail' ||
            currentScreen === 'Profile' ||
            currentScreen === 'TwoFactor' ||
            currentScreen === 'ChangePassword' ||
            currentScreen === 'Scanner'
          }
          onPress={() => handleNavigate('More')}
        />
      </View>

      {/* Sync progress toast */}
      <SyncProgressToast
        visible={isSyncingWithProgress || showSyncToast}
        progress={
          syncProgress?.total
            ? Math.round(((syncProgress?.current || 0) / syncProgress.total) * 100)
            : 0
        }
        total={syncProgress?.total || 0}
        current={syncProgress?.current || 0}
        failed={syncProgress?.failed || 0}
        isComplete={syncProgress?.isComplete || false}
        onDismiss={() => setShowSyncToast(false)}
        onRetry={handleRetrySync}
      />

      <StatusBar style="auto" />
    </View>
  );
}

export default function App() {
  // Top-level boundary: a render crash anywhere in the tree shows a graceful,
  // localized fallback instead of a white screen (release builds have no red
  // box). It wraps the providers so even a provider-level render error is
  // caught.
  return (
    <ErrorBoundary>
      <QueryClientProvider client={queryClient}>
        <AuthProvider apiBaseUrl={API_BASE_URL}>
          <MainApp />
        </AuthProvider>
      </QueryClientProvider>
    </ErrorBoundary>
  );
}

const styles = StyleSheet.create({
  container: {
    flex: 1,
    backgroundColor: colors.surfaceMuted,
  },
  loadingContainer: {
    flex: 1,
    backgroundColor: colors.white,
    alignItems: 'center',
    justifyContent: 'center',
  },
  loadingText: {
    fontSize: 16,
    color: colors.textMuted,
  },
  content: {
    flex: 1,
  },
  bottomNav: {
    flexDirection: 'row',
    backgroundColor: colors.white,
    borderTopWidth: 1,
    borderTopColor: colors.border,
    paddingBottom: 24,
    paddingTop: 8,
  },
});

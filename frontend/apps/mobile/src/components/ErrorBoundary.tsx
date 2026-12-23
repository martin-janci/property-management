/**
 * ErrorBoundary — top-level React error boundary.
 *
 * React render errors that escape a component tree unmount the whole app and
 * leave a white screen on a release build (the red box only shows in dev). This
 * boundary catches those render/lifecycle errors anywhere beneath it and shows a
 * graceful, localized fallback instead, with a "try again" action that clears
 * the error state and re-mounts the children.
 *
 * Error boundaries MUST be class components (there is no hook equivalent of
 * `componentDidCatch` / `getDerivedStateFromError`), so the catch/retry state
 * lives here while the fallback UI is a functional component that can use the
 * `useTranslation` hook — the class itself cannot.
 *
 * Note: a boundary only catches errors thrown during React's render/commit
 * phase. Errors in event handlers, timers, or async callbacks are not caught by
 * React and must be handled where they occur.
 */

import { Component, type ErrorInfo, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { StyleSheet, View } from 'react-native';
import { colors } from '../screens/shared/screenStyles';
import { ErrorState } from './states';

interface ErrorBoundaryProps {
  children: ReactNode;
  /** Optional override of the default full-screen fallback. */
  fallback?: (reset: () => void) => ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
}

/**
 * Localized fallback shown when a render error is caught. Reuses the shared
 * `ErrorState` placeholder so the crash screen matches the app's inline error
 * styling, and routes its copy through i18n (react-i18next convention).
 */
function ErrorBoundaryFallback({ onReset }: { onReset: () => void }) {
  const { t } = useTranslation();
  return (
    <View style={styles.container}>
      <ErrorState
        title={t('errors.errorBoundary.title', { defaultValue: 'Something went wrong' })}
        description={t('errors.errorBoundary.message', {
          defaultValue:
            'The app ran into an unexpected problem. You can try again, and if it keeps happening, please contact support.',
        })}
        onRetry={onReset}
        retryLabel={t('errors.errorBoundary.retry', { defaultValue: 'Try again' })}
      />
    </View>
  );
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { hasError: false };

  static getDerivedStateFromError(): ErrorBoundaryState {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    // Surface the crash for diagnostics. A real crash-reporting sink (Sentry,
    // etc.) can hook in here later; for now keep it visible in the JS logs.
    console.error('[ErrorBoundary] Uncaught render error:', error, info.componentStack);
  }

  reset = (): void => {
    this.setState({ hasError: false });
  };

  render(): ReactNode {
    if (this.state.hasError) {
      if (this.props.fallback) {
        return this.props.fallback(this.reset);
      }
      return <ErrorBoundaryFallback onReset={this.reset} />;
    }
    return this.props.children;
  }
}

const styles = StyleSheet.create({
  container: {
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: colors.background,
  },
});

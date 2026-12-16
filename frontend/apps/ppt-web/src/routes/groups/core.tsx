/**
 * Core route group.
 *
 * Auth, dashboard, settings, emergency, AI assistant, workflow automation, and
 * error/state surfaces — plus the `Home` landing page. These routes have no
 * per-feature data wrappers (pages self-resolve params/auth), so they are
 * grouped together. Extracted from App.tsx to keep the aggregator slim.
 */
import { lazy } from 'react';
import { useTranslation } from 'react-i18next';
import { Navigate, Route, useNavigate } from 'react-router-dom';
import { ProtectedRoute } from '../../components';
import { useAuth } from '../../contexts';
import { ManagerDashboardPage, ResidentDashboardPage } from '../../features/dashboard';
import {
  AccessibilitySettingsPage,
  AdvancedNotificationSettingsPage,
  AiChatPage,
  AuthCallbackPage,
  AutomationRulesPage,
  ChangePasswordPage,
  CreateRulePage,
  EditRulePage,
  EmergencyContactDirectoryPage,
  ExecutionMonitoringPage,
  ForbiddenPage,
  ForgotPasswordPage,
  LoginPage,
  NotFoundPage,
  NotificationSettingsPage,
  OAuthGrantsPage,
  OrganizationMembersPage,
  PrivacySettingsPage,
  ProfileEditPage,
  RegisterPage,
  ResetPasswordPage,
  ServerErrorPage,
  SessionExpiredPage,
  TemplateLibraryPage,
  TwoFactorAuthPage,
  VerifyEmailPage,
} from '../lazyRoutes';
import { isManagerRole, MANAGER_ROLES } from '../shared';

// Sessions management page (#966) — lazy-loaded.
const SessionsPage = lazy(() =>
  import('../../features/settings/pages/SessionsPage').then((m) => ({ default: m.SessionsPage }))
);

// Dashboard customize page (layout tenant-editor, Task 4) — lazy-loaded.
const DashboardCustomizePage = lazy(() =>
  import('../../features/layout/DashboardCustomizePage').then((m) => ({
    default: m.DashboardCustomizePage,
  }))
);

// Integrations settings page (Gap 83-1 — Airbnb OAuth & Sync) — lazy-loaded.
const IntegrationsPage = lazy(() =>
  import('../../features/settings').then((m) => ({ default: m.IntegrationsPage }))
);

// Portal Webhooks status page (Gap 83-3 — Real Estate Portal Webhooks) — lazy-loaded.
const PortalWebhooksPage = lazy(() =>
  import('../../features/settings').then((m) => ({ default: m.PortalWebhooksPage }))
);

/**
 * Resolve the role-appropriate dashboard landing path.
 *
 * Managers (per {@link isManagerRole} / `MANAGER_ROLES`) land on the manager
 * shell; every other role lands on the resident dashboard. Centralising the
 * path choice keeps the Home "Open dashboard" CTA and the bare-`/dashboard`
 * redirect ({@link DashboardIndexRedirect}) in lockstep so their targets
 * cannot drift apart.
 */
function dashboardPathForRole(
  role: string | undefined
): '/dashboard/manager' | '/dashboard/resident' {
  return isManagerRole(role) ? '/dashboard/manager' : '/dashboard/resident';
}

export function Home() {
  const { t } = useTranslation();
  const { isAuthenticated, user } = useAuth();
  const navigate = useNavigate();

  // `/` is the public landing page. A signed-in user has nothing to do here,
  // so send them straight to their role's dashboard (same target as the bare
  // `/dashboard` redirect).
  if (isAuthenticated) {
    return <Navigate to={dashboardPathForRole(user?.role)} replace />;
  }

  return (
    <div className="space-y-10">
      <section className="text-center py-10">
        <h1 className="text-3xl md:text-4xl font-bold mb-3">{t('home.title')}</h1>
        <p className="text-lg max-w-2xl mx-auto" style={{ color: 'var(--color-text-secondary)' }}>
          {t('home.tagline')}
        </p>
        <div className="mt-6 flex flex-wrap justify-center gap-3">
          <button
            type="button"
            onClick={() => navigate('/login')}
            className="btn-primary-token px-5 py-2.5 rounded-lg font-medium"
          >
            {t('auth.signIn')}
          </button>
          <button
            type="button"
            onClick={() => navigate('/register')}
            className="btn-outline-token px-5 py-2.5 rounded-lg font-medium"
          >
            {t('shell.createAccount', { defaultValue: 'Create account' })}
          </button>
        </div>
      </section>

      <section aria-labelledby="home-audiences" className="space-y-4">
        <h2 id="home-audiences" className="text-xl font-semibold text-center">
          {t('home.audiences.title')}
        </h2>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          {(['managers', 'owners', 'tenants'] as const).map((key) => (
            <article key={key} className="home-card">
              <h3 className="text-base font-semibold mb-1">{t(`home.audiences.${key}.title`)}</h3>
              <p className="text-sm home-card__text">{t(`home.audiences.${key}.text`)}</p>
            </article>
          ))}
        </div>
      </section>

      <section aria-labelledby="home-features" className="space-y-4">
        <h2 id="home-features" className="text-xl font-semibold text-center">
          {t('home.features.title')}
        </h2>
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          {(['faults', 'voting', 'communication', 'finance', 'meters', 'documents'] as const).map(
            (key) => (
              <article key={key} className="home-card">
                <h3 className="text-base font-semibold mb-1">{t(`home.features.${key}.title`)}</h3>
                <p className="text-sm home-card__text">{t(`home.features.${key}.text`)}</p>
              </article>
            )
          )}
        </div>
      </section>
    </div>
  );
}

/** Auth + profile routes (UC-14). */
export function authRoutes() {
  return (
    <>
      <Route path="/login" element={<LoginPage />} />
      {/* SSO / OAuth callback route (gap-79-2).
          Handles provider redirect: reads ?code=…&state=…,
          exchanges for PPT JWT tokens via tokenProvider,
          then redirects to /dashboard or stored return URL. */}
      <Route path="/auth/callback" element={<AuthCallbackPage />} />
      <Route path="/register" element={<RegisterPage />} />
      <Route path="/forgot-password" element={<ForgotPasswordPage />} />
      <Route path="/reset-password" element={<ResetPasswordPage />} />
      <Route path="/verify-email" element={<VerifyEmailPage />} />
      {/* Per-user account settings (UC-14). Auth-only, routed through the shared
          <ProtectedRoute> like every peer /settings/* route. These pages
          previously relied on an ad-hoc inline `if (!isAuthenticated) <Navigate
          to="/login">` guard that — unlike ProtectedRoute — never captured the
          return URL via @ppt/shared setReturnUrl, so a login triggered from one
          of these pages dropped the user on the default dashboard instead of
          back here (code-review `…core-authed-roots-adhoc-guard-gap`). Wrapping
          them in ProtectedRoute closes that gap and matches /settings/privacy. */}
      <Route
        path="/settings/password"
        element={
          <ProtectedRoute>
            <ChangePasswordPage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/settings/two-factor"
        element={
          <ProtectedRoute>
            <TwoFactorAuthPage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/settings/profile"
        element={
          <ProtectedRoute>
            <ProfileEditPage />
          </ProtectedRoute>
        }
      />
    </>
  );
}

/**
 * Bare-`/dashboard` role fan-out.
 *
 * Rendered inside a <ProtectedRoute> (auth-only), so it runs with an
 * authenticated user whose role is resolved. Managers land on the manager
 * shell; every other role lands on the resident dashboard. Using
 * {@link isManagerRole} keeps this in lockstep with the manager route's
 * MANAGER_ROLES gate and the Home "Open dashboard" CTA.
 */
export function DashboardIndexRedirect() {
  const { user } = useAuth();
  return <Navigate to={dashboardPathForRole(user?.role)} replace />;
}

/** Dashboard routes (Epic 124). */
export function dashboardRoutes() {
  return (
    <>
      {/* Bare /dashboard 404'd previously — redirect it to the role-appropriate
          dashboard so users typing the obvious URL get something useful. The
          redirect is wrapped in <ProtectedRoute> (auth-only) so it runs with a
          resolved, authenticated user; it then fans out by role via
          <DashboardIndexRedirect> — managers to /dashboard/manager, everyone
          else to /dashboard/resident. This keeps the manager shell role-gated
          (below) without denying residents who type the bare /dashboard URL. */}
      <Route
        path="/dashboard"
        element={
          <ProtectedRoute>
            <DashboardIndexRedirect />
          </ProtectedRoute>
        }
      />
      {/* Manager dashboard shell. Auth is not enough (#2998): the manager shell
          is manager-only, so it is role-gated to MANAGER_ROLES — the same
          single source of truth that drives isManagerRole / the Home CTA. A
          resident who navigates here directly gets the ProtectedRoute
          Access-Denied surface rather than the manager shell. */}
      <Route
        path="/dashboard/manager"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <ManagerDashboardPage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/dashboard/resident"
        element={
          <ProtectedRoute>
            <ResidentDashboardPage />
          </ProtectedRoute>
        }
      />
      {/* Dashboard layout customisation (Task 4, layout tenant-editor plan).
          Org-admin / super-admin only. */}
      <Route
        path="/dashboard/customize"
        element={
          <ProtectedRoute requiredRoles={['org_admin', 'super_admin']}>
            <DashboardCustomizePage />
          </ProtectedRoute>
        }
      />
    </>
  );
}

/**
 * Roles the api-server lets write emergency contacts (`is_emergency_manager`
 * in routes/emergency/shared.rs). Narrower than `MANAGER_ROLES`: technical and
 * property managers get 403 there.
 */
const EMERGENCY_MANAGER_ROLES: readonly string[] = [
  'manager',
  'org_admin',
  'super_admin',
  'platform_admin',
];

/** Route wrapper: emergency directory, read-only for non-managers. */
function EmergencyContactDirectoryPageRoute() {
  const { user } = useAuth();
  const canManage = user?.role != null && EMERGENCY_MANAGER_ROLES.includes(user.role);
  return <EmergencyContactDirectoryPage canManage={canManage} />;
}

/** Settings, emergency, AI, automation, and error/state surface routes. */
export function settingsRoutes() {
  return (
    <>
      {/* Emergency contacts route (Epic 62) */}
      <Route
        path="/emergency"
        element={
          <ProtectedRoute>
            <EmergencyContactDirectoryPageRoute />
          </ProtectedRoute>
        }
      />
      {/* Accessibility settings route (Epic 60). Auth-only, matching every peer
          /settings/* route: the page persists the signed-in user's own
          accessibility preferences, so it must not render for an anonymous
          visitor. It had no guard at all (not even an inline one), so wrapping
          it in <ProtectedRoute> both gates it and captures the return URL
          (code-review `…core-authed-roots-adhoc-guard-gap`). */}
      <Route
        path="/settings/accessibility"
        element={
          <ProtectedRoute>
            <AccessibilitySettingsPage />
          </ProtectedRoute>
        }
      />
      {/* Privacy settings route (Epic 63). Auth-only, matching every peer
          /settings/* route: the page loads the signed-in user's own GDPR
          privacy settings + data-export history from /api/v1/gdpr/*, so it must
          not render for an anonymous visitor (it is a per-user page, so it is
          auth-gated — not role-gated like the manager-only settings routes). */}
      <Route
        path="/settings/privacy"
        element={
          <ProtectedRoute>
            <PrivacySettingsPage />
          </ProtectedRoute>
        }
      />
      {/* OAuth Grants management route (Epic 10A, Story 10A-3) */}
      <Route
        path="/settings/oauth-grants"
        element={
          <ProtectedRoute>
            <OAuthGrantsPage />
          </ProtectedRoute>
        }
      />
      {/* Active sessions management (#966) */}
      <Route
        path="/settings/sessions"
        element={
          <ProtectedRoute>
            <SessionsPage />
          </ProtectedRoute>
        }
      />
      {/* Organization members + roles (gap audit round 6, P0-2) */}
      <Route
        path="/settings/members"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <OrganizationMembersPage />
          </ProtectedRoute>
        }
      />
      {/* External integrations — Airbnb OAuth & Sync (Gap 83-1) */}
      <Route
        path="/settings/integrations"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <IntegrationsPage />
          </ProtectedRoute>
        }
      />
      {/* Portal webhook delivery status — Real Estate Portal Webhooks (Gap 83-3).
          Manager-gated at the route level (not just the nav link): the dashboard
          exposes org-wide syndication stats, per-listing inquiry counts and
          last_error strings that residents must not read (issue #2322). */}
      <Route
        path="/settings/portal-webhooks"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <PortalWebhooksPage />
          </ProtectedRoute>
        }
      />
      {/* Notification preferences (Epic 8A, Story 8A.1) */}
      <Route
        path="/settings/notifications"
        element={
          <ProtectedRoute>
            <NotificationSettingsPage />
          </ProtectedRoute>
        }
      />
      {/* Advanced notification preferences (Epic 40) */}
      <Route
        path="/settings/notifications/advanced"
        element={
          <ProtectedRoute>
            <AdvancedNotificationSettingsPage />
          </ProtectedRoute>
        }
      />
      {/* AI Assistant chat (Epic 13, Story 13.1) — gap-sweep */}
      <Route
        path="/ai-assistant"
        element={
          <ProtectedRoute>
            <AiChatPage />
          </ProtectedRoute>
        }
      />
      {/* Workflow Automation (Epic 13) — gap-sweep.
        Paths match the pages' hard-coded navigate() targets. */}
      <Route
        path="/automations/rules"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <AutomationRulesPage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/automations/rules/new"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <CreateRulePage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/automations/rules/:id/edit"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <EditRulePage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/automations/templates"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <TemplateLibraryPage />
          </ProtectedRoute>
        }
      />
      <Route
        path="/automations/executions"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <ExecutionMonitoringPage />
          </ProtectedRoute>
        }
      />
    </>
  );
}

/** Error / state surface routes. */
export function errorRoutes() {
  return (
    <>
      <Route path="/forbidden" element={<ForbiddenPage />} />
      <Route path="/server-error" element={<ServerErrorPage />} />
      <Route path="/session-expired" element={<SessionExpiredPage />} />
      <Route path="*" element={<NotFoundPage />} />
    </>
  );
}

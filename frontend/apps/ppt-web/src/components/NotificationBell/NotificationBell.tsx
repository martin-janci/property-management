/**
 * Top-bar bell linking to the in-app notification inbox, with an unread badge
 * (gap audit R6 P1-8). The count is polled; it is a hint, not a source of truth.
 *
 * When the unread-count query is in an error state (401, network failure,
 * schema drift) the hook's `data` is `undefined`, which the old
 * `data: unread = 0` default silently collapsed into "0 unread" — implying the
 * user is caught up when we simply don't know. We now treat `isError` as a
 * distinct, indeterminate state: show a neutral error marker instead of a count
 * and label the bell "unread count unavailable" rather than implying zero.
 */
import { useUnreadNotificationCount } from '@ppt/api-client';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';

export function NotificationBell() {
  const { t } = useTranslation();
  const { data: unread = 0, isError } = useUnreadNotificationCount();

  const label = isError
    ? t('shell.inbox.bellError', {
        defaultValue: 'Notifications (unread count unavailable)',
      })
    : unread > 0
      ? t('shell.inbox.bellUnread', {
          count: unread,
          defaultValue: 'Notifications ({{count}} unread)',
        })
      : t('shell.inbox.title', { defaultValue: 'Notifications' });

  return (
    <Link to="/notifications" className="shell-bell" aria-label={label} title={label}>
      <span aria-hidden="true">🔔</span>
      {isError ? (
        <span className="shell-bell__badge shell-bell__badge--error" aria-hidden="true">
          !
        </span>
      ) : (
        unread > 0 && (
          <span className="shell-bell__badge" aria-hidden="true">
            {unread > 99 ? '99+' : unread}
          </span>
        )
      )}
    </Link>
  );
}

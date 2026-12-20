/**
 * 403 Forbidden page for the [locale] segment.
 *
 * Linked from the auth/permission flow when the user is signed in but lacks
 * the role required for a route. Runs as a server component so it uses
 * inline styles instead of styled-jsx (which is client-only).
 */

import type { CSSProperties } from 'react';
import { StateView } from '@/components/states';
import { Link } from '@/i18n/routing';

const linkStyle: CSSProperties = {
  padding: '10px 20px',
  borderRadius: 8,
  background: 'var(--ppt-color-primary)',
  color: 'var(--ppt-fg-on-accent)',
  fontWeight: 500,
  textDecoration: 'none',
  display: 'inline-block',
  textAlign: 'center',
};

export default function ForbiddenPage() {
  return (
    <StateView
      icon="🔒"
      code="403"
      title="Access denied"
      description="You don't have permission to view this page. Contact support if you think this is a mistake."
    >
      <Link href="/" style={linkStyle}>
        Back to home
      </Link>
    </StateView>
  );
}

/**
 * 403 Forbidden page for the [locale] segment.
 *
 * Linked from the auth/permission flow when the user is signed in but lacks
 * the role required for a route. Runs as a server component so it uses
 * inline styles instead of styled-jsx (which is client-only).
 */

import { getTranslations } from 'next-intl/server';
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

export default async function ForbiddenPage() {
  const t = await getTranslations('forbidden');
  return (
    <StateView icon="🔒" code="403" title={t('title')} description={t('description')}>
      <Link href="/" style={linkStyle}>
        {t('home')}
      </Link>
    </StateView>
  );
}

'use client';

/**
 * For-agents landing page — Reality Portal.
 * Screen-map: docs/screens/reality/for-agents.md
 *
 * All user-visible copy is sourced from the next-intl catalog
 * (`pages.forAgents.*`) so every supported locale (sk/cs/de/en/pl/hu) renders
 * translated text. `_mock.ts` holds only the locale-independent skeleton (ids,
 * icons, prices, layout flags). Guarded by src/i18n/for-agents-messages.test.ts.
 */

import { useTranslations } from 'next-intl';
import { Footer, Header } from '@/components/ui';
import { Link } from '@/i18n';
import { FEATURES, PRICING } from './_mock';

// TODO: replace pricing cards with @ppt/ui-kit/Card once available

export default function ForAgentsPage() {
  const t = useTranslations('pages.forAgents');
  return (
    <div
      data-i18n="pages.for-agents.root"
      style={{
        minHeight: '100vh',
        display: 'flex',
        flexDirection: 'column',
        background: 'var(--ppt-bg-app)',
      }}
    >
      <Header />

      <main style={{ flex: 1 }}>
        {/* Hero */}
        <section
          style={{
            background: 'linear-gradient(135deg, #0f172a 0%, #1e3a5f 100%)',
            padding: '80px 24px',
            textAlign: 'center',
          }}
        >
          <span
            style={{
              display: 'inline-block',
              padding: '5px 14px',
              borderRadius: 99,
              background: 'rgba(59,130,246,.2)',
              color: '#93c5fd',
              fontSize: '0.8125rem',
              fontWeight: 600,
              marginBottom: 20,
              textTransform: 'uppercase',
              letterSpacing: '.6px',
            }}
          >
            {t('heroBadge')}
          </span>
          <h1
            style={{
              fontSize: 'clamp(1.75rem, 4vw, 3rem)',
              fontWeight: 800,
              color: '#fff',
              lineHeight: 1.2,
              maxWidth: 720,
              margin: '0 auto 20px',
            }}
          >
            {t('heroTitle')}
          </h1>
          <p
            style={{
              fontSize: '1.125rem',
              color: 'rgba(255,255,255,.7)',
              maxWidth: 560,
              margin: '0 auto 36px',
            }}
          >
            {t('heroIntro')}
          </p>
          <div style={{ display: 'flex', gap: 14, justifyContent: 'center', flexWrap: 'wrap' }}>
            <a
              href="#pricing"
              style={{
                padding: '14px 32px',
                background: 'var(--ppt-color-primary, #2563eb)',
                color: '#fff',
                borderRadius: 8,
                fontWeight: 700,
                textDecoration: 'none',
                fontSize: '1rem',
              }}
            >
              {t('heroCtaPrimary')}
            </a>
            <a
              href="#features"
              style={{
                padding: '14px 32px',
                background: 'rgba(255,255,255,.1)',
                color: '#fff',
                borderRadius: 8,
                fontWeight: 600,
                textDecoration: 'none',
                fontSize: '1rem',
                border: '1px solid rgba(255,255,255,.2)',
              }}
            >
              {t('heroCtaSecondary')}
            </a>
          </div>
        </section>

        {/* Features grid */}
        <section id="features" style={{ maxWidth: 1100, margin: '0 auto', padding: '80px 24px' }}>
          <h2
            style={{
              fontSize: '1.75rem',
              fontWeight: 700,
              color: 'var(--ppt-fg-primary)',
              textAlign: 'center',
              marginBottom: 48,
            }}
          >
            {t('features')}
          </h2>
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))',
              gap: 24,
            }}
          >
            {FEATURES.map((feature) => (
              <div
                key={feature.id}
                style={{
                  background: 'var(--ppt-bg-surface)',
                  borderRadius: 12,
                  padding: '28px 24px',
                  boxShadow: '0 1px 4px rgba(0,0,0,.07)',
                }}
              >
                <div style={{ fontSize: '2rem', marginBottom: 14 }}>{feature.icon}</div>
                <h3
                  style={{
                    fontSize: '1.0625rem',
                    fontWeight: 700,
                    color: 'var(--ppt-fg-primary)',
                    margin: '0 0 8px',
                  }}
                >
                  {t(feature.titleKey)}
                </h3>
                <p
                  style={{
                    fontSize: '0.9rem',
                    color: 'var(--ppt-fg-secondary)',
                    lineHeight: 1.65,
                    margin: 0,
                  }}
                >
                  {t(feature.descKey)}
                </p>
              </div>
            ))}
          </div>
        </section>

        {/* Pricing */}
        <section
          id="pricing"
          style={{ background: 'var(--ppt-bg-subtle, #f8fafc)', padding: '80px 24px' }}
        >
          <div style={{ maxWidth: 1000, margin: '0 auto' }}>
            <h2
              style={{
                fontSize: '1.75rem',
                fontWeight: 700,
                color: 'var(--ppt-fg-primary)',
                textAlign: 'center',
                marginBottom: 8,
              }}
            >
              {t('pricing')}
            </h2>
            <p style={{ color: 'var(--ppt-fg-secondary)', textAlign: 'center', marginBottom: 48 }}>
              {t('pricingSubtitle')}
            </p>
            {/* TODO: replace with @ppt/ui-kit/Card once available */}
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fit, minmax(260px, 1fr))',
                gap: 24,
                alignItems: 'start',
              }}
            >
              {PRICING.map((plan) => {
                // `t.raw(...)` is typed `unknown` and resolves to a non-array
                // (e.g. undefined) when the plan-feature message is
                // missing/misconfigured; guard before mapping so a bad catalog
                // degrades to an empty bullet list instead of crashing render.
                const rawFeatures = t.raw(plan.featuresKey);
                const planFeatures: string[] = Array.isArray(rawFeatures) ? rawFeatures : [];
                return (
                  <div
                    key={plan.id}
                    style={{
                      background: plan.highlighted
                        ? 'var(--ppt-color-primary, #2563eb)'
                        : 'var(--ppt-bg-surface)',
                      borderRadius: 14,
                      padding: '32px 24px',
                      boxShadow: plan.highlighted
                        ? '0 8px 24px rgba(37,99,235,.35)'
                        : '0 1px 4px rgba(0,0,0,.08)',
                      position: 'relative',
                      transform: plan.highlighted ? 'scale(1.03)' : 'none',
                      color: plan.highlighted ? '#fff' : 'inherit',
                    }}
                  >
                    {plan.highlighted && (
                      <span
                        style={{
                          position: 'absolute',
                          top: -12,
                          left: '50%',
                          transform: 'translateX(-50%)',
                          background: '#facc15',
                          color: '#713f12',
                          padding: '4px 14px',
                          borderRadius: 99,
                          fontSize: '0.75rem',
                          fontWeight: 700,
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {t('pricingPopularBadge')}
                      </span>
                    )}
                    <div style={{ fontSize: '1.125rem', fontWeight: 700, marginBottom: 4 }}>
                      {t(plan.nameKey)}
                    </div>
                    <div
                      style={{
                        fontSize: '2.5rem',
                        fontWeight: 800,
                        lineHeight: 1.1,
                        marginBottom: 4,
                      }}
                    >
                      {plan.currency}
                      {plan.price}
                    </div>
                    <div style={{ fontSize: '0.875rem', opacity: 0.7, marginBottom: 24 }}>
                      / {t('pricePeriodMonth')}
                    </div>
                    <ul
                      style={{
                        listStyle: 'none',
                        padding: 0,
                        margin: '0 0 28px',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 10,
                      }}
                    >
                      {planFeatures.map((f) => (
                        <li
                          key={f}
                          style={{
                            display: 'flex',
                            gap: 8,
                            alignItems: 'flex-start',
                            fontSize: '0.9375rem',
                          }}
                        >
                          <span
                            style={{
                              color: plan.highlighted
                                ? 'rgba(255,255,255,.8)'
                                : 'var(--ppt-color-success, #10b981)',
                              flexShrink: 0,
                            }}
                          >
                            ✓
                          </span>
                          {f}
                        </li>
                      ))}
                    </ul>
                    <Link
                      href="/auth/register"
                      style={{
                        display: 'block',
                        textAlign: 'center',
                        textDecoration: 'none',
                        boxSizing: 'border-box',
                        width: '100%',
                        padding: '12px',
                        background: plan.highlighted ? '#fff' : 'var(--ppt-color-primary, #2563eb)',
                        color: plan.highlighted ? 'var(--ppt-color-primary, #2563eb)' : '#fff',
                        border: 'none',
                        borderRadius: 8,
                        fontWeight: 700,
                        fontSize: '0.9375rem',
                        cursor: 'pointer',
                      }}
                    >
                      {t('planCta')}
                    </Link>
                  </div>
                );
              })}
            </div>
          </div>
        </section>

        {/* CTA band */}
        <section
          style={{ maxWidth: 800, margin: '0 auto', padding: '72px 24px', textAlign: 'center' }}
        >
          <h2
            style={{
              fontSize: '1.75rem',
              fontWeight: 800,
              color: 'var(--ppt-fg-primary)',
              marginBottom: 12,
            }}
          >
            {t('ctaTitle')}
          </h2>
          <p style={{ color: 'var(--ppt-fg-secondary)', marginBottom: 28 }}>{t('ctaIntro')}</p>
          <Link
            href="/contact"
            style={{
              display: 'inline-block',
              padding: '14px 32px',
              background: 'var(--ppt-color-primary, #2563eb)',
              color: '#fff',
              borderRadius: 8,
              fontWeight: 700,
              textDecoration: 'none',
              fontSize: '1rem',
            }}
          >
            {t('ctaButton')}
          </Link>
        </section>
      </main>

      <Footer />
    </div>
  );
}

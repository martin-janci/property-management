'use client';

/**
 * Price map page — choropleth of district/city prices.
 * Screen-map: docs/screens/reality/price-map.md
 *
 * Data comes from reality-server's `/api/v1/price-map` aggregation via
 * `usePriceMap` (@ppt/reality-api-client). The server groups by city and
 * carries no map geometry, so SVG outlines live in `_geometry.ts` as
 * presentational scaffolding; every district the API returns still appears
 * in the list and insights even without a matching outline.
 */

import {
  type DistrictPriceData,
  type PriceMapPropertyType,
  usePriceMap,
} from '@ppt/reality-api-client';
import { SegmentedControl } from '@ppt/ui-kit';
import { useLocale, useTranslations } from 'next-intl';
import { useMemo, useState } from 'react';
import { Footer, Header } from '@/components/ui';
import { formatNumber, formatPrice } from '@/lib/format';
import { geometryFor, priceToColor } from './_geometry';

// TODO: replace filter strip with @ppt/ui-kit/ChipGroup once available

type TransactionType = 'sale' | 'rent';

// Labels resolve through next-intl at render time (see `pages.priceMap.*`)
// so the strip follows the active locale instead of the Slovak literals it
// previously hardcoded.
const PROPERTY_OPTIONS: { value: PriceMapPropertyType; labelKey: string }[] = [
  { value: 'all', labelKey: 'propertyAll' },
  { value: 'apartment', labelKey: 'propertyApartment' },
  { value: 'house', labelKey: 'propertyHouse' },
  { value: 'land', labelKey: 'propertyLand' },
];

const fmtPrice = (v: number | null | undefined, locale: string) =>
  v == null ? '—' : formatPrice(Math.round(v), locale);

export default function PriceMapPage() {
  const t = useTranslations('pages.priceMap');
  const locale = useLocale();
  const [transactionType, setTransactionType] = useState<TransactionType>('sale');
  const [propertyType, setPropertyType] = useState<PriceMapPropertyType>('all');
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const { data, isLoading, isError } = usePriceMap({
    mode: transactionType,
    propertyType,
  });

  const districts: DistrictPriceData[] = data?.districts ?? [];
  const selected = districts.find((d) => d.district_id === selectedId) ?? null;

  // Insights derived from live data — no mock constants.
  const insights = useMemo(() => {
    const priced = districts.filter((d) => d.avg_price_per_m2 != null);
    const avgPpm2 = priced.length
      ? priced.reduce((s, d) => s + (d.avg_price_per_m2 as number), 0) / priced.length
      : null;
    const dearest = priced.reduce<DistrictPriceData | null>(
      (best, d) =>
        best == null || (d.avg_price_per_m2 as number) > (best.avg_price_per_m2 as number)
          ? d
          : best,
      null
    );
    const trending = districts
      .filter((d) => d.trend_pct_qoq != null)
      .reduce<DistrictPriceData | null>(
        (best, d) =>
          best == null || (d.trend_pct_qoq as number) > (best.trend_pct_qoq as number) ? d : best,
        null
      );
    const totalListings = districts.reduce((s, d) => s + d.listing_count, 0);

    return [
      {
        label: t('insightAvgPrice'),
        value: fmtPrice(avgPpm2, locale),
        trend: t('locationsCount', { count: priced.length }),
      },
      {
        label: t('insightDearest'),
        value: dearest?.district_name ?? '—',
        trend: dearest ? `${fmtPrice(dearest.avg_price_per_m2, locale)} / m²` : '',
      },
      {
        label: t('insightTrending'),
        value: trending?.district_name ?? '—',
        trend:
          trending?.trend_pct_qoq != null
            ? t('qoq', {
                value: `${trending.trend_pct_qoq > 0 ? '+' : ''}${trending.trend_pct_qoq}`,
              })
            : '',
      },
      {
        label: t('activeListings'),
        value: formatNumber(totalListings, locale),
        trend: t('locationsCount', { count: districts.length }),
      },
    ];
  }, [districts, locale, t]);

  const mappable = districts.filter((d) => geometryFor(d.district_id, d.district_name));

  return (
    <div
      data-i18n="pages.price-map.root"
      style={{
        minHeight: '100vh',
        display: 'flex',
        flexDirection: 'column',
        background: 'var(--ppt-bg-app)',
      }}
    >
      <Header />

      <main style={{ flex: 1 }}>
        {/* Filter strip */}
        <div
          style={{
            background: 'var(--ppt-bg-surface)',
            borderBottom: '1px solid var(--ppt-border-default, #e5e7eb)',
            padding: '14px 24px',
            display: 'flex',
            gap: 16,
            alignItems: 'center',
            flexWrap: 'wrap',
          }}
        >
          <h1
            style={{
              fontSize: '1.25rem',
              fontWeight: 800,
              color: 'var(--ppt-fg-primary)',
              margin: 0,
              flexShrink: 0,
            }}
          >
            {t('h1')}
          </h1>
          <SegmentedControl
            options={[
              { value: 'sale', label: t('sale') },
              { value: 'rent', label: t('rent') },
            ]}
            value={transactionType}
            onChange={(value) => setTransactionType(value as TransactionType)}
          />
          {/* TODO: replace with @ppt/ui-kit/ChipGroup once available */}
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {PROPERTY_OPTIONS.map((opt) => (
              <button
                key={opt.value}
                type="button"
                onClick={() => setPropertyType(opt.value)}
                style={{
                  padding: '6px 14px',
                  borderRadius: 99,
                  border: `1px solid ${propertyType === opt.value ? 'var(--ppt-color-primary, #2563eb)' : 'var(--ppt-border-default, #e5e7eb)'}`,
                  background:
                    propertyType === opt.value
                      ? 'var(--ppt-color-primary-light, #dbeafe)'
                      : 'transparent',
                  color:
                    propertyType === opt.value
                      ? 'var(--ppt-color-primary, #2563eb)'
                      : 'var(--ppt-fg-secondary)',
                  fontWeight: propertyType === opt.value ? 600 : 400,
                  cursor: 'pointer',
                  fontSize: '0.875rem',
                }}
              >
                {t(opt.labelKey)}
              </button>
            ))}
          </div>
        </div>

        <div className="price-map-grid">
          {/* SVG Map */}
          <div
            style={{
              background: 'var(--ppt-bg-subtle, #f1f5f9)',
              position: 'relative',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              padding: 24,
            }}
          >
            {isLoading ? (
              <div style={{ color: 'var(--ppt-fg-secondary)', fontSize: '0.9375rem' }}>
                {t('loading')}
              </div>
            ) : isError ? (
              <div style={{ color: 'var(--ppt-color-danger, #ef4444)', fontSize: '0.9375rem' }}>
                {t('loadError')}
              </div>
            ) : mappable.length === 0 ? (
              <div
                style={{
                  color: 'var(--ppt-fg-secondary)',
                  fontSize: '0.9375rem',
                  textAlign: 'center',
                  maxWidth: 360,
                }}
              >
                {t('noGeometry')}
              </div>
            ) : (
              <svg
                viewBox="0 80 400 200"
                style={{ width: '100%', maxWidth: 600, height: 'auto' }}
                aria-label={t('mapAriaLabel')}
              >
                {mappable.map((district) => (
                  <path
                    key={district.district_id}
                    d={geometryFor(district.district_id, district.district_name)}
                    fill={priceToColor(district.avg_price_per_m2)}
                    opacity={selectedId === district.district_id ? 1 : 0.7}
                    stroke="#fff"
                    strokeWidth={2}
                    style={{ cursor: 'pointer', transition: 'opacity .15s' }}
                    onClick={() =>
                      setSelectedId(
                        selectedId === district.district_id ? null : district.district_id
                      )
                    }
                    aria-label={district.district_name}
                  >
                    {/* Single template-string child avoids the SSR/CSR
                        whitespace-handling mismatch that triggered Next.js's
                        "hydration error" overlay on first paint. */}
                    <title>{`${district.district_name}: ${fmtPrice(district.avg_price_per_m2, locale)} / m²`}</title>
                  </path>
                ))}
              </svg>
            )}

            {/* Legend */}
            <div
              style={{
                position: 'absolute',
                bottom: 24,
                left: 24,
                background: 'rgba(255,255,255,.9)',
                borderRadius: 8,
                padding: '10px 14px',
                fontSize: '0.8125rem',
                color: 'var(--ppt-fg-secondary)',
              }}
            >
              <div style={{ fontWeight: 600, marginBottom: 6, color: 'var(--ppt-fg-primary)' }}>
                {t('legendTitle')}
              </div>
              {[
                { color: '#65a30d', label: t('legendUnder', { price: fmtPrice(3500, locale) }) },
                {
                  color: '#d97706',
                  label: t('legendRange', {
                    from: fmtPrice(3500, locale),
                    to: fmtPrice(5000, locale),
                  }),
                },
                {
                  color: '#ea580c',
                  label: t('legendRange', {
                    from: fmtPrice(5000, locale),
                    to: fmtPrice(5500, locale),
                  }),
                },
                { color: '#dc2626', label: t('legendOver', { price: fmtPrice(5500, locale) }) },
              ].map((item) => (
                <div
                  key={item.label}
                  style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 3 }}
                >
                  <span
                    style={{
                      width: 14,
                      height: 14,
                      borderRadius: 3,
                      background: item.color,
                      flexShrink: 0,
                    }}
                  />
                  {item.label}
                </div>
              ))}
            </div>
          </div>

          {/* Right panel */}
          <div
            style={{
              background: 'var(--ppt-bg-surface)',
              borderLeft: '1px solid var(--ppt-border-default, #e5e7eb)',
              overflow: 'auto',
            }}
          >
            {selected ? (
              <div style={{ padding: '28px 24px' }}>
                <button
                  type="button"
                  onClick={() => setSelectedId(null)}
                  style={{
                    background: 'none',
                    border: 'none',
                    color: 'var(--ppt-color-primary, #2563eb)',
                    cursor: 'pointer',
                    padding: 0,
                    marginBottom: 16,
                    fontSize: '0.875rem',
                  }}
                >
                  ← {t('backToOverview')}
                </button>
                <h2
                  style={{
                    fontSize: '1.25rem',
                    fontWeight: 800,
                    color: 'var(--ppt-fg-primary)',
                    margin: '0 0 20px',
                  }}
                >
                  {selected.district_name}
                </h2>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
                  {[
                    {
                      label: t('detailAvgPrice'),
                      value: fmtPrice(selected.avg_price_per_m2, locale),
                    },
                    {
                      label: t('detailTrend'),
                      value:
                        selected.trend_pct_qoq == null
                          ? '—'
                          : `${selected.trend_pct_qoq > 0 ? '+' : ''}${selected.trend_pct_qoq} %`,
                      positive: (selected.trend_pct_qoq ?? 0) > 0,
                    },
                    {
                      label: t('activeListings'),
                      value: formatNumber(selected.listing_count, locale),
                    },
                  ].map((row) => (
                    <div
                      key={row.label}
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                      }}
                    >
                      <span style={{ fontSize: '0.875rem', color: 'var(--ppt-fg-secondary)' }}>
                        {row.label}
                      </span>
                      <span
                        style={{
                          fontWeight: 700,
                          color:
                            'positive' in row
                              ? row.positive
                                ? 'var(--ppt-color-success-dark, #047857)'
                                : 'var(--ppt-color-danger, #ef4444)'
                              : 'var(--ppt-fg-primary)',
                        }}
                      >
                        {row.value}
                      </span>
                    </div>
                  ))}
                </div>
                <a
                  href={`/listings?city=${encodeURIComponent(selected.district_name)}`}
                  style={{
                    display: 'block',
                    marginTop: 24,
                    padding: '11px',
                    background: 'var(--ppt-color-primary, #2563eb)',
                    color: '#fff',
                    borderRadius: 8,
                    textAlign: 'center',
                    fontWeight: 700,
                    textDecoration: 'none',
                    fontSize: '0.9375rem',
                  }}
                >
                  {t('viewListings')}
                </a>
              </div>
            ) : (
              <div style={{ padding: '28px 24px' }}>
                <h2
                  style={{
                    fontSize: '1.0625rem',
                    fontWeight: 700,
                    color: 'var(--ppt-fg-primary)',
                    margin: '0 0 6px',
                  }}
                >
                  {t('overviewTitle')}
                </h2>
                <p
                  style={{
                    fontSize: '0.875rem',
                    color: 'var(--ppt-fg-secondary)',
                    marginBottom: 20,
                  }}
                >
                  {t('clickHint')}
                </p>
                {isLoading ? (
                  <p style={{ fontSize: '0.875rem', color: 'var(--ppt-fg-secondary)' }}>
                    {t('loading')}
                  </p>
                ) : isError ? (
                  <p style={{ fontSize: '0.875rem', color: 'var(--ppt-color-danger, #ef4444)' }}>
                    {t('loadError')}
                  </p>
                ) : districts.length === 0 ? (
                  <p style={{ fontSize: '0.875rem', color: 'var(--ppt-fg-secondary)' }}>
                    {t('noData')}
                  </p>
                ) : (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                    {districts.map((d) => (
                      <button
                        key={d.district_id}
                        type="button"
                        onClick={() => setSelectedId(d.district_id)}
                        style={{
                          display: 'flex',
                          justifyContent: 'space-between',
                          alignItems: 'center',
                          padding: '12px 14px',
                          background: 'var(--ppt-bg-subtle, #f8fafc)',
                          borderRadius: 8,
                          border: '1px solid var(--ppt-border-default, #e5e7eb)',
                          cursor: 'pointer',
                          textAlign: 'left',
                        }}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                          <span
                            style={{
                              width: 12,
                              height: 12,
                              borderRadius: 3,
                              background: priceToColor(d.avg_price_per_m2),
                              flexShrink: 0,
                            }}
                          />
                          <span
                            style={{
                              fontSize: '0.875rem',
                              color: 'var(--ppt-fg-primary)',
                              fontWeight: 500,
                            }}
                          >
                            {d.district_name}
                          </span>
                        </div>
                        <span
                          style={{
                            fontSize: '0.875rem',
                            fontWeight: 700,
                            color: 'var(--ppt-fg-primary)',
                            flexShrink: 0,
                          }}
                        >
                          {fmtPrice(d.avg_price_per_m2, locale)}/m²
                        </span>
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>

        {/* Insights band */}
        <div
          style={{
            background: 'var(--ppt-bg-surface)',
            borderTop: '1px solid var(--ppt-border-default, #e5e7eb)',
            padding: '24px',
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(180px, 1fr))',
            gap: 16,
          }}
        >
          {insights.map((insight) => (
            <div key={insight.label}>
              <div
                style={{
                  fontSize: '0.75rem',
                  color: 'var(--ppt-fg-muted, #9ca3af)',
                  textTransform: 'uppercase',
                  letterSpacing: '.5px',
                  marginBottom: 4,
                }}
              >
                {insight.label}
              </div>
              <div
                style={{
                  fontSize: '1.25rem',
                  fontWeight: 800,
                  color: 'var(--ppt-fg-primary)',
                  marginBottom: 2,
                }}
              >
                {insight.value}
              </div>
              <div style={{ fontSize: '0.8125rem', color: 'var(--ppt-fg-secondary)' }}>
                {insight.trend}
              </div>
            </div>
          ))}
        </div>
      </main>

      <Footer />

      <style jsx>{`
        /* Map + detail-panel grid. Stacks on mobile so the fixed 340 px
           panel doesn't overflow the viewport (+13 px observed at 375 px
           before this rule). Height clamp stays in both layouts. */
        .price-map-grid {
          display: grid;
          grid-template-columns: 1fr;
          min-height: 500px;
        }
        @media (min-width: 768px) {
          .price-map-grid {
            grid-template-columns: 1fr 340px;
            height: calc(100vh - 200px);
          }
        }
      `}</style>
    </div>
  );
}

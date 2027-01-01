'use client';

import type { ListingDetail } from '@ppt/reality-api-client';
import { useTranslations } from 'next-intl';
import { Component, type ErrorInfo, type MouseEvent, type ReactNode } from 'react';
import type { ResolvedScreen } from '../../lib/layout';
import type { ListingRegistry } from './sections/registry';

// ---------------------------------------------------------------------------
// Warn-once guard
// ---------------------------------------------------------------------------

const warnedTypes = new Set<string>();

// ---------------------------------------------------------------------------
// Placeholder
// ---------------------------------------------------------------------------

export function Placeholder() {
  const t = useTranslations('layout');
  return (
    <div className="layout-placeholder" role="status">
      <p className="layout-placeholder__title">{t('placeholderTitle')}</p>
      <p className="layout-placeholder__body">{t('placeholderBody')}</p>
      <style jsx>{`
        .layout-placeholder {
          min-height: 96px;
          border: 2px dashed #ccc;
          display: flex;
          flex-direction: column;
          align-items: center;
          justify-content: center;
          padding: 16px;
          color: #888;
        }
        .layout-placeholder__title {
          font-weight: 600;
          margin: 0 0 4px;
        }
        .layout-placeholder__body {
          margin: 0;
          font-size: 0.875rem;
        }
      `}</style>
    </div>
  );
}

// ---------------------------------------------------------------------------
// SectionBoundary — minimal class error boundary (reality-web has no reusable one)
// ---------------------------------------------------------------------------

interface BoundaryState {
  hasError: boolean;
}

class SectionBoundary extends Component<{ children: ReactNode }, BoundaryState> {
  constructor(props: { children: ReactNode }) {
    super(props);
    this.state = { hasError: false };
  }

  static getDerivedStateFromError(_error: Error): BoundaryState {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    // Surface the failure so a crashing section is visible in logs/observability
    // instead of being silently masked by the <Placeholder /> fallback. Sibling
    // isolation (render-the-fallback) is intentional; swallowing the error is not.
    console.error('reality-web layout section boundary caught:', error, info.componentStack);
  }

  render() {
    if (this.state.hasError) {
      return <Placeholder />;
    }
    return this.props.children;
  }
}

// ---------------------------------------------------------------------------
// LayoutSections
// ---------------------------------------------------------------------------

export interface LayoutSectionsProps {
  layout: ResolvedScreen;
  listing: ListingDetail;
  registry: ListingRegistry;
  /** When set, every section wrapper intercepts clicks (capture phase),
   *  calls preventDefault + stopPropagation, and invokes this callback
   *  with the section type. When unset: no listener, clicks pass through. */
  onSectionClick?: (type: string) => void;
}

/**
 * Renders a resolved listing-detail layout defensively (spec §4):
 * - unknown type → skip + warn once per type
 * - placeholder presentation → <Placeholder />
 * - crashing section → <Placeholder /> via SectionBoundary; siblings unaffected
 * - listing forwarded to every section component
 * - every row wrapped in <div data-layout-section={type}> for preview-bridge targeting
 */
export function LayoutSections({ layout, listing, registry, onSectionClick }: LayoutSectionsProps) {
  return (
    <div className="layout-sections">
      {layout.sections.map((section, index) => {
        const def = registry[section.type];
        // A resolved layout may repeat a section type, so `type` alone is not a
        // unique key. The section list is a stable, server-ordered sequence
        // (no client-side reorder/insert), so `type` + position is both stable
        // and unique for reconciliation.
        const key = `${section.type}-${index}`;
        if (!def) {
          if (!warnedTypes.has(section.type)) {
            warnedTypes.add(section.type);
            console.warn(`layout: unknown section type ${section.type} — skipped`);
          }
          return null;
        }

        const handleClickCapture = onSectionClick
          ? (e: MouseEvent) => {
              e.preventDefault();
              e.stopPropagation();
              onSectionClick(section.type);
            }
          : undefined;

        if (section.presentation === 'placeholder') {
          return (
            <div key={key} data-layout-section={section.type} onClickCapture={handleClickCapture}>
              <Placeholder />
            </div>
          );
        }
        const Component = def.component;
        return (
          <div key={key} data-layout-section={section.type} onClickCapture={handleClickCapture}>
            <SectionBoundary>
              <Component listing={listing} mode={section.mode} props={section.props} />
            </SectionBoundary>
          </div>
        );
      })}
      <style jsx>{`
        .layout-sections {
          display: flex;
          flex-direction: column;
          gap: 24px;
        }
      `}</style>
    </div>
  );
}

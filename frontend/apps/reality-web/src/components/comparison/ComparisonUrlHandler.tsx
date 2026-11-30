/**
 * Handles shared comparison URLs by loading listings from IDs.
 *
 * Epic 51 - Story 51.3: Share Comparison
 */

'use client';

import type { ListingSummary } from '@ppt/reality-api-client';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';

import { useComparison } from '../../lib/comparison-context';
import { getApiBase } from '../../lib/env';
import { toSafeLogMessage } from '../../lib/safe-error';
import { parseListingSummary } from './listingSummarySchema';

interface ComparisonUrlHandlerProps {
  sharedIds: string[];
}

export function ComparisonUrlHandler({ sharedIds }: ComparisonUrlHandlerProps) {
  const t = useTranslations('comparison');
  const { listings, addToComparison } = useComparison();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    // Skip if no shared IDs or if we already have listings
    if (sharedIds.length === 0 || listings.length > 0) {
      return;
    }

    const loadSharedListings = async () => {
      setLoading(true);
      setError(null);

      try {
        // Fetch each listing by ID
        const fetchPromises = sharedIds.slice(0, 4).map(async (id) => {
          // Hit reality-server's canonical listing endpoint via getApiBase()
          // (the same pattern every other reality-web client fetcher uses).
          // The previous bare `/api/listings/${id}` targeted a Next.js API
          // route that does not exist, so every shared comparison URL 404'd.
          //
          // `id` originates from the fully attacker-controlled `?ids=` query
          // param. `parseSharedIdsParam` already allow-lists each id to the
          // UUID shape upstream, so a path-traversal / absolute-URL / query-
          // injection segment never reaches here. `encodeURIComponent` is the
          // belt-and-suspenders at the sink (mirroring `realtor-api.ts`): even
          // if an un-narrowed id ever slipped through, it is encoded so it
          // cannot break out of the `{id}` path segment.
          const response = await fetch(`${getApiBase()}/api/v1/listings/${encodeURIComponent(id)}`);
          if (!response.ok) {
            throw new Error(`Failed to load listing ${id} (HTTP ${response.status})`);
          }
          // Validate the 200 body at the API boundary instead of trusting it
          // via an unchecked `as Promise<ListingSummary>` cast. A malformed or
          // partial body (upstream/proxy partial response, a 200 HTML error
          // page, a null/primitive/array JSON body) is rejected here —
          // mirroring the listing detail path's `parseListingDetail` guard —
          // so it never reaches `ComparisonView` to render garbage or throw.
          const listing = parseListingSummary(await response.json());
          if (!listing) {
            throw new Error(`Malformed listing body for ${id}`);
          }
          return listing;
        });

        // Resolve every id independently so one bad/missing listing degrades
        // gracefully (it is dropped) instead of blanking the whole shared
        // comparison. `Promise.all` used to reject on the first failure, so a
        // single stale/invalid id in a shared URL wiped out every listing.
        const results = await Promise.allSettled(fetchPromises);

        const loadedListings: ListingSummary[] = [];
        for (const result of results) {
          if (result.status === 'fulfilled') {
            if (result.value) {
              loadedListings.push(result.value);
            }
          } else {
            // Skip the bad id but keep the rest of the comparison intact.
            // Log only a sanitized message — an api-client rejection carries
            // the originating request body on fields like config.data, so the
            // raw object must never reach the console sink.
            console.error('Error loading shared listing:', toSafeLogMessage(result.reason));
          }
        }

        // Add each successfully loaded listing to comparison.
        for (const listing of loadedListings) {
          addToComparison(listing);
        }

        // Only surface the error state when NOTHING could be loaded — a
        // partial success still yields a usable comparison.
        if (loadedListings.length === 0) {
          setError(t('loadError'));
        }
      } catch (err) {
        setError(t('loadError'));
        console.error('Error loading shared listings:', toSafeLogMessage(err));
      } finally {
        setLoading(false);
      }
    };

    loadSharedListings();
  }, [sharedIds, listings.length, addToComparison, t]);

  if (loading) {
    return (
      <div className="loading-shared">
        <div className="spinner" />
        <p>{t('loading')}</p>
        <style jsx>{`
          .loading-shared {
            display: flex;
            flex-direction: column;
            align-items: center;
            padding: 24px;
            color: var(--ppt-fg-muted);
          }
          .spinner {
            width: 32px;
            height: 32px;
            border: 3px solid var(--ppt-border-default);
            border-top-color: var(--ppt-color-primary);
            border-radius: 50%;
            animation: spin 0.8s linear infinite;
            margin-bottom: 12px;
          }
          @keyframes spin {
            to {
              transform: rotate(360deg);
            }
          }
        `}</style>
      </div>
    );
  }

  if (error) {
    return (
      <div className="error-message" role="alert">
        <p>{error}</p>
        <style jsx>{`
          .error-message {
            background: var(--ppt-color-danger-light);
            border: 1px solid var(--ppt-color-danger-light);
            border-radius: 8px;
            padding: 16px;
            margin-bottom: 24px;
            color: var(--ppt-color-danger-hover);
          }
          p {
            margin: 0;
          }
        `}</style>
      </div>
    );
  }

  return null;
}

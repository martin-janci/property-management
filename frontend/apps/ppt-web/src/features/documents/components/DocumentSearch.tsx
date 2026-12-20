/**
 * Document Search Interface (Story 39.1).
 *
 * Full-text search with highlighted snippets and filters.
 */

import {
  type AccessScope,
  DOCUMENT_CATEGORIES,
  type DocumentSearchRequest,
  type DocumentSearchResult,
  type OcrStatus,
  useDocumentSearch,
} from '@ppt/api-client';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { DocumentSearchResult as SearchResultCard } from './DocumentSearchResult';

/** i18n keys for the audience filter chip labels (7a-3). */
const ACCESS_SCOPE_LABEL_KEYS: Record<AccessScope, string> = {
  organization: 'documents.search.audience.organization',
  building: 'documents.search.audience.building',
  unit: 'documents.search.audience.unit',
  user: 'documents.search.audience.user',
  public: 'documents.search.audience.public',
};

interface DocumentSearchProps {
  organizationId: string;
  buildingId?: string;
  onSelectDocument?: (documentId: string) => void;
}

export function DocumentSearch({
  organizationId,
  buildingId,
  onSelectDocument,
}: DocumentSearchProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [selectedCategories, setSelectedCategories] = useState<string[]>([]);
  const [ocrStatusFilter, setOcrStatusFilter] = useState<OcrStatus[]>([]);
  const [hasSummaryFilter, setHasSummaryFilter] = useState<boolean | undefined>();
  const [dateFrom, setDateFrom] = useState<string>('');
  const [dateTo, setDateTo] = useState<string>('');
  // RLS-aware audience filter (7a-3): forwarded to backend; server enforces RLS on top.
  const [accessScopeFilter, setAccessScopeFilter] = useState<AccessScope | undefined>();

  // Debounce search query. The pending timer id lives in a ref (not a closure
  // variable) so the unmount cleanup below can clear it. Without that cleanup a
  // keystroke within the 300ms window leaves a timer pending across unmount,
  // which then fires setDebouncedQuery on an unmounted component
  // (setState-after-unmount — a leaked timer).
  const debounceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const debounceTimeout = useCallback((value: string) => {
    if (debounceTimerRef.current) {
      clearTimeout(debounceTimerRef.current);
    }
    debounceTimerRef.current = setTimeout(() => setDebouncedQuery(value), 300);
  }, []);

  // Clear any pending debounce timer on unmount.
  useEffect(() => {
    return () => {
      if (debounceTimerRef.current) {
        clearTimeout(debounceTimerRef.current);
        debounceTimerRef.current = null;
      }
    };
  }, []);

  const handleQueryChange = useCallback(
    (e: React.ChangeEvent<HTMLInputElement>) => {
      const value = e.target.value;
      setQuery(value);
      debounceTimeout(value);
    },
    [debounceTimeout]
  );

  // Build search request
  const searchRequest: DocumentSearchRequest = useMemo(
    () => ({
      query: debouncedQuery,
      organization_id: organizationId,
      building_id: buildingId,
      categories: selectedCategories.length > 0 ? selectedCategories : undefined,
      ocr_status: ocrStatusFilter.length > 0 ? ocrStatusFilter : undefined,
      has_summary: hasSummaryFilter,
      date_from: dateFrom || undefined,
      date_to: dateTo || undefined,
      // Audience pre-filter: sent to backend; RLS is enforced server-side on top.
      access_scope: accessScopeFilter,
      limit: 20,
    }),
    [
      debouncedQuery,
      organizationId,
      buildingId,
      selectedCategories,
      ocrStatusFilter,
      hasSummaryFilter,
      dateFrom,
      dateTo,
      accessScopeFilter,
    ]
  );

  const { data, isLoading, error } = useDocumentSearch(searchRequest);

  const toggleCategory = (category: string) => {
    setSelectedCategories((prev) =>
      prev.includes(category) ? prev.filter((c) => c !== category) : [...prev, category]
    );
  };

  const toggleOcrStatus = (status: OcrStatus) => {
    setOcrStatusFilter((prev) =>
      prev.includes(status) ? prev.filter((s) => s !== status) : [...prev, status]
    );
  };

  return (
    <div className="document-search">
      {/* Search Input */}
      <div className="search-header">
        <div className="search-input-container">
          <svg
            className="search-icon"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
            width="20"
            height="20"
            aria-hidden="true"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={2}
              d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"
            />
          </svg>
          <input
            type="text"
            value={query}
            onChange={handleQueryChange}
            placeholder={t('documents.search.placeholder')}
            className="search-input"
          />
          {isLoading && <span className="loading-spinner" />}
        </div>
      </div>

      {/* Filters */}
      <div className="search-filters">
        {/* Category Filter */}
        <fieldset className="filter-group">
          <legend className="filter-label">{t('documents.search.categories')}</legend>
          <div className="filter-chips">
            {DOCUMENT_CATEGORIES.map((category) => (
              <button
                key={category}
                type="button"
                onClick={() => toggleCategory(category)}
                className={`filter-chip ${selectedCategories.includes(category) ? 'active' : ''}`}
                aria-pressed={selectedCategories.includes(category)}
              >
                {t(`documents.category.${category}`, { defaultValue: category })}
              </button>
            ))}
          </div>
        </fieldset>

        {/* OCR Status Filter */}
        <fieldset className="filter-group">
          <legend className="filter-label">{t('documents.search.ocrStatus')}</legend>
          <div className="filter-chips">
            {(['completed', 'pending', 'processing', 'failed'] as OcrStatus[]).map((status) => (
              <button
                key={status}
                type="button"
                onClick={() => toggleOcrStatus(status)}
                className={`filter-chip ${ocrStatusFilter.includes(status) ? 'active' : ''}`}
                aria-pressed={ocrStatusFilter.includes(status)}
              >
                {t(`documents.search.ocr.${status}`)}
              </button>
            ))}
          </div>
        </fieldset>

        {/* Audience / Access Scope Filter (RLS-aware, 7a-3) */}
        <fieldset className="filter-group">
          <legend className="filter-label">{t('documents.search.audienceLegend')}</legend>
          <div className="filter-chips">
            {(Object.keys(ACCESS_SCOPE_LABEL_KEYS) as AccessScope[]).map((scope) => (
              <button
                key={scope}
                type="button"
                onClick={() => setAccessScopeFilter((prev) => (prev === scope ? undefined : scope))}
                className={`filter-chip ${accessScopeFilter === scope ? 'active' : ''}`}
                aria-pressed={accessScopeFilter === scope}
                title={t('documents.search.audienceTitle', {
                  audience: t(ACCESS_SCOPE_LABEL_KEYS[scope]),
                })}
              >
                {t(ACCESS_SCOPE_LABEL_KEYS[scope])}
              </button>
            ))}
          </div>
        </fieldset>

        {/* Date Range */}
        <div className="filter-group">
          <span className="filter-label">{t('documents.search.dateRange')}</span>
          <div className="date-inputs">
            <input
              type="date"
              value={dateFrom}
              onChange={(e) => setDateFrom(e.target.value)}
              className="date-input"
              aria-label={t('aria.fromDate')}
            />
            <span>{t('documents.search.dateTo')}</span>
            <input
              type="date"
              value={dateTo}
              onChange={(e) => setDateTo(e.target.value)}
              className="date-input"
              aria-label={t('aria.toDate')}
            />
          </div>
        </div>

        {/* Summary Filter */}
        <div className="filter-group">
          <label className="filter-checkbox">
            <input
              type="checkbox"
              checked={hasSummaryFilter === true}
              onChange={(e) => setHasSummaryFilter(e.target.checked ? true : undefined)}
            />
            {t('documents.search.hasSummary')}
          </label>
        </div>
      </div>

      {/* Results */}
      <div className="search-results">
        {error && (
          <div className="error-message" role="alert">
            {t('documents.search.error')}
          </div>
        )}

        {data && debouncedQuery.length >= 2 && (
          <div className="results-header">
            <span>{t('documents.search.found', { count: data.total, ms: data.took_ms })}</span>
          </div>
        )}

        {data?.results.map((result: DocumentSearchResult) => (
          <SearchResultCard
            key={result.document.id}
            result={result}
            onClick={() => onSelectDocument?.(result.document.id)}
          />
        ))}

        {data && data.results.length === 0 && debouncedQuery.length >= 2 && (
          <div className="no-results">
            {t('documents.search.noResults', { query: debouncedQuery })}
          </div>
        )}

        {debouncedQuery.length > 0 && debouncedQuery.length < 2 && (
          <div className="search-hint">{t('documents.search.minChars', { count: 2 })}</div>
        )}
      </div>

      <style>{`
        .document-search {
          display: flex;
          flex-direction: column;
          gap: 1rem;
        }

        .search-header {
          position: sticky;
          top: 0;
          background: var(--ppt-bg-surface);
          z-index: 10;
          padding: 0.5rem 0;
        }

        .search-input-container {
          display: flex;
          align-items: center;
          gap: 0.5rem;
          padding: 0.75rem 1rem;
          border: 1px solid var(--ppt-border-default);
          border-radius: 0.5rem;
          background: var(--ppt-bg-app);
        }

        .search-input-container:focus-within {
          border-color: var(--ppt-brand-500);
          box-shadow: 0 0 0 3px rgba(59, 130, 246, 0.1);
        }

        .search-icon {
          color: var(--ppt-fg-subtle);
          flex-shrink: 0;
        }

        .search-input {
          flex: 1;
          border: none;
          background: transparent;
          font-size: 1rem;
          outline: none;
        }

        .loading-spinner {
          width: 20px;
          height: 20px;
          border: 2px solid var(--ppt-border-default);
          border-top-color: var(--ppt-brand-500);
          border-radius: 50%;
          animation: spin 0.6s linear infinite;
        }

        @keyframes spin {
          to { transform: rotate(360deg); }
        }

        .search-filters {
          display: flex;
          flex-wrap: wrap;
          gap: 1rem;
          padding: 1rem;
          background: var(--ppt-bg-app);
          border-radius: 0.5rem;
        }

        .filter-group {
          display: flex;
          flex-direction: column;
          gap: 0.5rem;
          border: none;
          padding: 0;
          margin: 0;
        }

        .filter-label {
          font-size: 0.875rem;
          font-weight: 500;
          color: var(--ppt-fg-secondary);
          padding: 0;
        }

        .filter-chips {
          display: flex;
          flex-wrap: wrap;
          gap: 0.25rem;
        }

        .filter-chip {
          padding: 0.25rem 0.75rem;
          font-size: 0.75rem;
          border: 1px solid var(--ppt-border-default);
          border-radius: 9999px;
          background: var(--ppt-bg-surface);
          color: var(--ppt-fg-muted);
          cursor: pointer;
          transition: all 0.15s;
        }

        .filter-chip:hover {
          border-color: var(--ppt-brand-500);
          color: var(--ppt-brand-500);
        }

        .filter-chip.active {
          background: var(--ppt-brand-500);
          border-color: var(--ppt-brand-500);
          color: var(--ppt-fg-on-accent);
        }

        .date-inputs {
          display: flex;
          align-items: center;
          gap: 0.5rem;
        }

        .date-input {
          padding: 0.25rem 0.5rem;
          border: 1px solid var(--ppt-border-default);
          border-radius: 0.25rem;
          font-size: 0.875rem;
        }

        .filter-checkbox {
          display: flex;
          align-items: center;
          gap: 0.5rem;
          font-size: 0.875rem;
          color: var(--ppt-fg-secondary);
          cursor: pointer;
        }

        .search-results {
          display: flex;
          flex-direction: column;
          gap: 0.75rem;
        }

        .results-header {
          font-size: 0.875rem;
          color: var(--ppt-fg-muted);
          padding: 0.5rem 0;
        }

        .error-message {
          padding: 1rem;
          background: var(--ppt-color-danger-light);
          border: 1px solid var(--ppt-color-danger-light);
          border-radius: 0.5rem;
          color: var(--ppt-color-danger-hover);
        }

        .no-results,
        .search-hint {
          padding: 2rem;
          text-align: center;
          color: var(--ppt-fg-muted);
        }
      `}</style>
    </div>
  );
}

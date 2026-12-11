/**
 * Shared state surfaces for reality-web.
 *
 * Convention: reach for these primitives instead of hand-rolling a local
 * loading/empty/error block. For a load failure with a retry affordance, use
 * `ErrorState` (it already renders `role="alert"`, a retry button, and pulls
 * default copy from the shared `states.*` catalog) rather than a private copy.
 */

export type { EmptyStateProps } from './EmptyState';
export { EmptyState } from './EmptyState';
export type { ErrorStateProps } from './ErrorState';
export { ErrorState } from './ErrorState';
export type { LoadingSkeletonProps } from './LoadingSkeleton';
export { LoadingSkeleton } from './LoadingSkeleton';
export type { StateViewProps } from './StateView';
export { StateView } from './StateView';

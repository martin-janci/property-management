/**
 * MetricCard component for displaying financial KPIs.
 */

interface MetricCardProps {
  title: string;
  value: string | number;
  subtitle?: string;
  trend?: {
    value: number;
    label: string;
    isPositive?: boolean;
  };
  icon?: React.ReactNode;
  className?: string;
  /**
   * While true the value is still being fetched: render a skeleton placeholder
   * instead of `value`. This keeps a loading metric from showing a formatted
   * zero (e.g. "€0.00") that a user would read as a real figure.
   */
  isLoading?: boolean;
  /** Accessible label for the loading skeleton (e.g. "Loading…"). */
  loadingLabel?: string;
}

export function MetricCard({
  title,
  value,
  subtitle,
  trend,
  icon,
  className = '',
  isLoading = false,
  loadingLabel,
}: MetricCardProps) {
  return (
    <div className={`bg-white rounded-lg shadow p-6 ${className}`}>
      <div className="flex items-start justify-between">
        <div className="flex-1">
          <p className="text-sm font-medium text-gray-500">{title}</p>
          {isLoading ? (
            <div
              className="mt-2 h-9 w-32 bg-gray-200 rounded animate-pulse"
              role="status"
              aria-live="polite"
              aria-label={loadingLabel}
            />
          ) : (
            <p className="mt-2 text-3xl font-semibold text-gray-900">{value}</p>
          )}
          {!isLoading && subtitle && <p className="mt-1 text-sm text-gray-500">{subtitle}</p>}
          {!isLoading && trend && (
            <div className="mt-2 flex items-center">
              <span
                className={`text-sm font-medium ${
                  trend.isPositive ? 'text-green-600' : 'text-red-600'
                }`}
              >
                {trend.isPositive ? '↑' : '↓'} {Math.abs(trend.value)}%
              </span>
              <span className="ml-2 text-sm text-gray-500">{trend.label}</span>
            </div>
          )}
        </div>
        {icon && <div className="ml-4 flex-shrink-0 text-gray-400">{icon}</div>}
      </div>
    </div>
  );
}

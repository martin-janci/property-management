# Migration 00256 — `portfolio_trends` legacy DELETE: prod safety note

> Scope: the irreversible `DELETE` in
> `backend/crates/db/migrations/00256_portfolio_trends_exclude_endless_legacy_backfill.sql`.
> Audience: DBAs / release engineers applying pending migrations to production,
> and data-protection reviewers.
> Grounded in code as of branch
> `auto-impl/pm-data-confirm-the-00256-delete-legacy-9aca1072`
> (migration 00256 shipped in PR #4061, commit `b98d481e5`).

## TL;DR

- Migration 00256 runs an **unrecoverable `DELETE`** against `portfolio_trends`.
- The delete is **semantically correct and acceptable for production** — see
  [Why the delete is acceptable](#why-the-delete-is-acceptable).
- **Before applying 00256 to prod**, a DBA MUST (a) record the affected row
  count and (b) take a recoverable backup of the matched rows. Both steps are
  spelled out below. The count cannot be taken from CI / the cloud runner —
  it requires a query against the live production database.
- This file is documentation only; it does **not** modify migration 00256.
  Editing the `.sql` would change its SQLx checksum and break the migrator on
  every database where 00256 is already applied (the same immutability reason
  stated in the header of 00252).

## What the migration deletes

The exact statement (00256, lines 27–29):

```sql
DELETE FROM portfolio_trends
WHERE trend_end IS NOT NULL   -- a legacy 00091 trend-analysis row
  AND end_value IS NULL;      -- with no scalar to honestly represent
```

- `trend_end` / `end_value` are legacy columns created by
  `00091_create_portfolio_analytics.sql` (the coarse-grained 00091
  trend-ANALYSIS model: `trend_start..trend_end` with
  `start/end/min/max/avg_value`).
- New-grain rows written by `PortfolioAnalyticsRepository::record_trend`
  (the per-`recorded_at` scalar model added by 00252) leave the legacy
  columns NULL, so `trend_end IS NOT NULL` targets **only** legacy rows.
- Of those legacy rows, only the ones with `end_value IS NULL` are deleted.
  Legacy rows that carry a real `end_value` were backfilled by 00252 as
  `value = end_value` and are **left untouched**.

## Why the delete is acceptable

00252 backfilled every legacy row with `value = COALESCE(value, end_value, 0)`.
For legacy rows whose `end_value` was NULL this fabricated a **`0` reading** for
a row that carries no scalar that can honestly become `value`. Per the 00256
header, that fabricated `0` is wrong in three concrete ways:

1. `get_trends` returns the fabricated `0` as if it were a genuine data point.
2. `record_trend` picks the `0` up as a real `previous_value` baseline; the
   `prev == 0` branch then silently reports `change_pct = 0` for the next real
   reading.
3. `value = 0` is indistinguishable from a legitimately-zero KPI (e.g. 0%
   occupancy).

These rows cannot be represented in the new per-`recorded_at` grain, so
excluding (deleting) them is preferable to surfacing an invented value. The
delete is also **idempotent**: on a fresh database the rows do not exist when
00256 runs, and re-running removes nothing further.

**Conclusion:** the delete is acceptable for production. The only residual risk
is that it is irreversible, which the mandatory backup below neutralises.

## Mandatory pre-apply steps (DBA, against production)

> These run against the **live production** database, so they are **not**
> executed by CI, by `just verify`, or by this cloud runner. They are a manual
> DBA checklist to perform in the same maintenance window, immediately **before**
> migration 00256 is applied.

### 1. Record the affected row count

```sql
SELECT count(*) AS rows_00256_will_delete
FROM portfolio_trends
WHERE trend_end IS NOT NULL
  AND end_value IS NULL;
```

Record the result here (and in the release ticket) before proceeding:

| Environment | Affected row count | Captured by | Date (UTC) |
|-------------|--------------------|-------------|------------|
| production  | _TBD — fill in from the query above_ | _DBA_ | _TBD_ |

> Row-count confirmation is intentionally left `TBD`: it can only come from a
> query against the production database by a DBA / release engineer, which is
> not available from CI or the cloud implementer runner.

### 2. Take a recoverable backup of the matched rows

The `DELETE` cannot be rolled back once the migration commits, so snapshot the
exact rows it will remove. Either option is sufficient; the in-DB snapshot
(2a) is the fastest to restore from.

**2a. In-database snapshot table (preferred):**

```sql
CREATE TABLE portfolio_trends_00256_legacy_backup AS
SELECT *
FROM portfolio_trends
WHERE trend_end IS NOT NULL
  AND end_value IS NULL;

-- sanity: this must equal the count from step 1
SELECT count(*) FROM portfolio_trends_00256_legacy_backup;
```

**2b. Off-database CSV export (for cold storage / audit):**

```bash
psql "$DATABASE_URL" -c "\copy (
  SELECT * FROM portfolio_trends
  WHERE trend_end IS NOT NULL AND end_value IS NULL
) TO 'portfolio_trends_00256_deleted_rows.csv' WITH (FORMAT csv, HEADER true)"
```

`SELECT *` captures every column (including the legacy 00091 analysis columns
and the 00252-added `recorded_at` / `value` / `period_type` columns), so the
snapshot is a complete record of what was removed.

### 3. Emergency restore (only if the delete must be reverted)

From the in-DB snapshot taken in 2a:

```sql
INSERT INTO portfolio_trends
SELECT * FROM portfolio_trends_00256_legacy_backup;
```

Caveat: restoring reintroduces the fabricated `value = 0` baselines that 00256
exists to remove, and these rows must satisfy the
`unique_portfolio_trend_point` constraint
(`UNIQUE NULLS NOT DISTINCT (organization_id, building_id, metric_name,
recorded_at, period_type)`) added by 00252. Restore is a break-glass action
only; prefer re-deriving trends from source data.

### 4. Clean up the snapshot

Once the release is confirmed healthy, drop the in-DB snapshot so it is not
mistaken for live data:

```sql
DROP TABLE IF EXISTS portfolio_trends_00256_legacy_backup;
```

## Sign-off checklist

- [ ] Row count recorded in the table above and in the release ticket.
- [ ] Recoverable backup taken (2a and/or 2b) and its location noted.
- [ ] Backup row count matches the step-1 count.
- [ ] Migration 00256 applied.
- [ ] Post-apply spot check: `SELECT count(*) FROM portfolio_trends WHERE
      trend_end IS NOT NULL AND end_value IS NULL;` returns `0`.
- [ ] Snapshot table dropped after the release is confirmed healthy.

## References

- Migration: `backend/crates/db/migrations/00256_portfolio_trends_exclude_endless_legacy_backfill.sql`
- Prior backfill: `backend/crates/db/migrations/00252_reconcile_portfolio_trends_and_comparisons.sql`
- Legacy table: `backend/crates/db/migrations/00091_create_portfolio_analytics.sql`
- Migration conventions / missing `just seed` recipe: `.claude/skills/ppt-db-migrations/SKILL.md`

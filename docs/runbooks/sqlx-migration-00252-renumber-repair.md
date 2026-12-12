# SQLx migration `00252` renumber — pre-deploy repair path

**Applies to:** every environment (dev, staging, any long-lived DB) that may
have run migrations against `backend/crates/db/migrations/` between
2026-12-02 and the deploy of the renumbered set.
**Renumber PRs:** #4030 (landed on `dev` as commit `8a957049b`) / #4024 (same
fix). Both rename `00252_automation_engine.sql` → `00254_automation_engine.sql`
with **no SQL content change**.
**Date:** 2026-12-07

---

## TL;DR

The renumber is safe on a fresh database and on any environment that recorded
version `252` as the **reconcile** migration. It is **NOT** safe — the server
will refuse to boot — on any environment that recorded version `252` as the
**automation_engine** migration. That is the *expected* state of every
environment that ran migrations during the duplicate-`00252` window, because
sqlx applies the two colliding files in alphabetical order (`automation` before
`reconcile`) and aborts before reconcile commits.

Run the [diagnostic](#1-diagnostic-run-against-each-environment-first) against
each DB **before** deploying the renumbered binary. If it reports the
automation state, run the [Case B repair](#case-b-252--automation_engine-repair-required)
first. The repair is a single transaction that moves one bookkeeping row — no
schema change, no re-run of DDL.

---

## Why the renumber can break an existing environment

sqlx tracks applied migrations in `_sqlx_migrations`, keyed by the numeric
`version` parsed from each filename's leading digits. The description is derived
from the rest of the filename (underscores → spaces) and the `checksum` is the
SHA-384 of the file's bytes.

At server startup the api-server / reality-server run `db::run_migrations`
(`MIGRATOR.run(pool)`, `backend/crates/db/src/lib.rs`). sqlx 0.9's
`Migrator::run`:

1. **Validates** every already-applied migration *before* applying anything new:
   - applied version whose checksum differs from the local file of the same
     version → `MigrateError::VersionMismatch` → **run aborts, server does not
     boot**;
   - applied version with no local file of that version → `VersionMissing`
     (gated by `ignore_missing`, which this project leaves at the default
     `false`).
2. Then applies every local migration whose version is **not** in
   `_sqlx_migrations`, in ascending version order. sqlx 0.9 applies a
   lower-versioned pending migration even after a higher version is already
   recorded — there is no out-of-order error — so filling the freed `252`/`253`
   slots after `254` is already present is fine.

### The duplicate-`00252` window

Two PRs independently grabbed version `00252`:

| File | Merged | sqlx `description` | SHA-384 checksum |
|------|--------|--------------------|------------------|
| `00252_reconcile_portfolio_trends_and_comparisons.sql` | #3985, 2026-12-02 10:33 | `reconcile portfolio trends and comparisons` | `757d167b352bd4287696e4cd3d792004f9c878d59a01f368949ed7a1a040cdf393f8549c7f744dc84efe035aa4cd6668` |
| `00252_automation_engine.sql` (now `00254_…`) | #3794, 2026-12-02 14:24 | `automation engine` | `a858481f3d0fa7238cfb246d2a55c096f29c972c9dfefda64e03f4c26daa74279a4e214bf5d2ffe838dc661820c97c3a` |

(The renumber did not touch the file bytes, so the checksum of
`00254_automation_engine.sql` is still `a858…`.)

Once #3794 merged on top of #3985, any `migrate run` saw **two** files at
version `252`. sqlx sorts them by version then filename, so it:

1. applies `00252_automation_engine.sql` first → commits a `_sqlx_migrations`
   row `version=252, description='automation engine', checksum=a858…,
   success=true`;
2. attempts `00252_reconcile_…` next → `INSERT` collides on
   `_sqlx_migrations_pkey` → that transaction rolls back and the whole run
   errors out.

So the realistic post-collision state is **`252 = automation`, reconcile never
ran, `00253_invoice_number_unique_issued_only` never ran** (the run aborted at
`252`, before reaching `253`). This is exactly the backend-CI-red state that
motivated the renumber.

### What the renumber does to each state

| DB state before deploy | After deploying the renumbered set | Verdict |
|------------------------|-------------------------------------|---------|
| **A** — `252 = reconcile` (checksum `757d…`) | local `252` = reconcile → checksum matches; `254` = automation is new → applies; `253` applies | **OK, no repair** |
| **B** — `252 = automation` (checksum `a858…`) | local `252` = reconcile but DB `252` checksum is `a858…` → **`VersionMismatch` → server will not boot** | **REPAIR REQUIRED** |
| **C** — no `252` row at all (fresh / behind) | `252`, `253`, `254` all pending → apply in order | **OK, no repair** |
| **D** — `254` already present | nothing to do for `254`; `252`/`253` applied if still pending | **OK (already migrated/repaired)** |

> A forward "repair migration" **cannot** fix state B: sqlx validates the
> checksum of the applied `252` row *before* it would ever reach a new
> migration, so the mismatch aborts the run first. The repair must be an
> out-of-band SQL statement run against the DB **before** the renumbered binary
> starts.

---

## 1. Diagnostic — run against each environment first

```sql
-- Which migration (if any) does this DB hold at the contested versions?
SELECT version,
       description,
       success,
       encode(checksum, 'hex') AS checksum_hex,
       installed_on
FROM   _sqlx_migrations
WHERE  version IN (252, 253, 254)
ORDER  BY version;
```

Interpret the `252` row:

- `description = 'reconcile portfolio trends and comparisons'` /
  `checksum_hex = 757d…` → **State A**. No repair. Deploy normally.
- `description = 'automation engine'` / `checksum_hex = a858…` → **State B**.
  Run the Case B repair below, then deploy.
- **no row for `252`** → **State C**. No repair. Deploy normally.
- a row for `254` already present → **State D**. No repair.
- `success = false` on any contested row → the previous run left it **dirty**;
  sqlx will return `MigrateError::Dirty` on boot. Resolve the dirty row (confirm
  the migration's objects exist, then set `success = true`, or delete the row
  and let it re-apply if the migration is idempotent) *before* applying the
  renumber repair.

PPT databases are per-target (`ppt_dev`, `ppt_staging`, …). Run the diagnostic
once per target DB; different targets can be in different states.

---

## Case A — `252 = reconcile` (no repair)

Nothing to do. Deploy the renumbered binary. On boot sqlx validates `252`
(reconcile, checksum matches), then applies `253` (invoice) and `254`
(automation) as pending. Both `00254_automation_engine.sql` and
`00253_…` are safe to apply cleanly here.

---

## Case B — `252 = automation_engine` (repair required)

The automation DDL has physically run (the `252` row committed
`success=true`); the reconcile and invoice DDL have **not**. Goal: move the
bookkeeping row for automation to its new home (`254`) **without re-running its
DDL**, then let sqlx apply reconcile (`252`) and invoice (`253`) normally on the
next boot. Every statement in all three migrations is idempotent
(`ADD COLUMN IF NOT EXISTS`, `CREATE INDEX IF NOT EXISTS`,
`DROP POLICY IF EXISTS … CREATE POLICY`, `UPDATE …`, `ALTER COLUMN SET/DROP NOT
NULL`), so even a partially-present schema is safe.

Run **before** deploying the renumbered binary (i.e. while the old binary is
still what last touched this DB, or with the DB quiesced):

```sql
BEGIN;

-- Re-point the automation bookkeeping row from 252 to its new version 254.
-- The automation DDL already ran; we only move the row. The checksum is
-- unchanged because the renumber did not alter the file bytes, so the
-- deployed binary's local 00254 file (checksum a858…) will validate against it.
UPDATE _sqlx_migrations
SET    version     = 254,
       description = 'automation engine'
WHERE  version  = 252
  AND  checksum = decode(
         'a858481f3d0fa7238cfb246d2a55c096f29c972c9dfefda64e03f4c26daa74279a4e214bf5d2ffe838dc661820c97c3a',
         'hex');

-- Exactly one row must have moved. If this prints 0, the DB was NOT in
-- State B (re-run the diagnostic); if >1, stop and investigate.
-- (psql prints "UPDATE 1" on success.)

-- Do NOT insert a row for version 252 or 253: the reconcile and invoice
-- migrations have not run. Leaving those slots empty lets sqlx apply the
-- real DDL on the next boot.

COMMIT;
```

Then deploy. On boot sqlx:

1. validates `254` = automation (checksum `a858…`) → matches → OK;
2. sees `252` (reconcile) and `253` (invoice) pending → applies them in order
   (lower-than-`254` is fine in sqlx 0.9) → both idempotent → success.

### Verify the repair

```sql
SELECT version, description, success, encode(checksum,'hex') AS checksum_hex
FROM   _sqlx_migrations
WHERE  version IN (252, 253, 254)
ORDER  BY version;
-- Expected after a successful post-repair boot:
--  252 | reconcile portfolio trends and comparisons | t | 757d…
--  253 | invoice number unique issued only          | t | <253 checksum>
--  254 | automation engine                          | t | a858…
```

---

## Alternative repair — checksum reset only (NOT sufficient here)

A "reset the checksum" repair (`UPDATE _sqlx_migrations SET checksum = <local
252 checksum> WHERE version = 252`) would silence the `VersionMismatch`, but it
is **wrong** for this renumber: it would tell sqlx that version `252` is the
reconcile migration while the reconcile DDL never ran, *and* it would then let
sqlx apply `00254_automation_engine.sql` a second time. The automation
migration is idempotent so the re-apply would not error, but the reconcile
schema changes would silently never happen. Use the row-move repair above
instead. A bare checksum reset is only appropriate when a migration's **content
legitimately changed** and the schema already matches the new content — which is
not the case for a pure renumber.

---

## Checklist

- [ ] Run the [diagnostic](#1-diagnostic-run-against-each-environment-first) on
      every target DB (dev, staging, any other live `ppt_*`).
- [ ] For each **State B** DB: run the Case B repair transaction, confirm
      `UPDATE 1`.
- [ ] Resolve any `success = false` / dirty row first.
- [ ] Deploy the renumbered binary (PR #4030 / #4024).
- [ ] Confirm boot succeeded and re-run the [verify query](#verify-the-repair);
      all three of `252`/`253`/`254` present with `success = t`.

# API error-sanitization policy

Status: **accepted** · Scope: **api-server + reality-server** · First decision: unknown-FK → typed 400

Reality-server is internet-facing and api-server is manager-facing; neither may
return raw database driver text to a client. Raw `sqlx` errors carry SQL, table,
column and constraint names, SQLSTATE codes and sometimes pool / TLS state —
none of which an API client should ever see.

## Decision 1 — an unknown FK is a typed `400`, never a `500` or raw body

An **unknown FK** is a foreign-key reference carried in *already-validated*
request input (the body deserialized and passed the handler's own checks) that
points at a row which does not exist. Postgres rejects the write with SQLSTATE
`23503` (a foreign-key violation).

A `23503` from validated input is a **client** error — the caller named a
parent record that isn't there — so it must surface as:

- HTTP **`400 Bad Request`**, not `500`; and
- a **typed, fixed body** (`code = INVALID_REFERENCE`,
  `message = "A referenced record does not exist"`) — never the raw Postgres
  error, which would leak the constraint / table names.

This generalizes two independent instances that already reached the same shape:

- **PR #4127** (`record_trend`, `POST /portfolio-analytics/trends`): validated
  the `metric_name` catalog FK up front and returned a typed `400`
  (`UNKNOWN_METRIC`) instead of echoing the raw
  `portfolio_trends_metric_name_fkey` violation.
- The inline `db_error` helper in `api-server/src/routes/budgets.rs`:
  `23503 → 400 INVALID_REFERENCE`, `23505 → 409`, else sanitized `500`.

### Canonical helper

One helper encodes the decision for both servers (both depend on `api-core`):

```rust
// backend/crates/api-core/src/errors.rs
api_core::errors::sanitized_pm_call_error(context, &e)
// 23503 FK violation      -> (400, { code: "INVALID_REFERENCE", ... })
// anything else           -> (500, { code: "DATABASE_ERROR", ... })  [full error logged]
api_core::errors::is_foreign_key_violation(&e) -> bool
```

Detection is by the structured `sqlx::error::ErrorKind`, never the free-text
message (which drifts across driver / Postgres releases).

#### How handlers apply it

A handler that writes validated input carrying a foreign key routes the repo
error through the helper instead of a generic `500`/raw arm:

```rust
state
    .some_repo
    .insert(org_id, req)
    .await
    .map_err(|e| api_core::errors::sanitized_pm_call_error("insert thing", &e))?;
```

Handlers that can cheaply pre-check the reference (as `record_trend` does for
`metric_name`) should keep doing so for a more actionable, field-named message;
the helper is the backstop for the rest and the canonical mapping for the
`400 INVALID_REFERENCE` contract.

Reality-server handlers that already classify via
`crate::util::errors::classify_db_error` / `db_error_or` should pass
`DbErrorClass::ForeignKeyViolation → 400` to stay consistent with this decision.

## Companion contracts (tracked separately)

The broader PM-call sanitization sweep — no raw DB error body, no stack trace,
no SQLSTATE leak across the financial / lease / llm_document watch modules
(#4125, #4127) — is tracked as its own action and will extend this document
with those contracts.

# Workflow Automation Logs & Report Executions — Retention & PII Audit

> Scope: `workflow_automation_logs` (`trigger_data`, `actions_executed`,
> `error_message`) and `report_executions` — the automation / report-execution
> history tables.
> Audience: platform data engineers, data-protection / GDPR reviewers.
> Grounded in code as of branch
> `auto-impl/pm-data-audit-retention-and-pii-for-work-61915706` (origin/dev,
> which includes merged PRs #3972 and #3973).
> Trigger: pm-data backlog item — "Audit retention and PII for
> `workflow_automation_logs.trigger_data` and report-execution history; check
> whether the false-success fixes in #3972 / #3973 changed what gets logged."

## TL;DR

1. **PRs #3972 / #3973 did NOT change what is persisted to the database.**
   They edited the low-level `integrations::workflow_executor` crate, which is
   **not** the production automation path and is **not** a writer to
   `workflow_automation_logs`. The only behavioural change there is that
   `send_email` / `send_notification` now return an explicit
   `ActionNotImplemented` error instead of a fake `{"sent": true}`, and their
   `tracing` call moved from `info!` to `warn!` (application logs, not the DB).
   No new payload or PII is written to any table as a result of those PRs.

2. **There is a real, pre-existing retention/PII gap** in the *production*
   automation path (`api-server`): resolved recipient e-mail addresses and the
   full trigger context are persisted into `workflow_automation_logs`
   **indefinitely** — there is no retention bound, TTL, or cleanup job for this
   table anywhere in the codebase. This is the concern this audit was opened to
   check, and it is genuine. A retention policy is defined below (§4) and a
   follow-up enforcement ticket is recommended (§5).

3. `report_executions` stores only file metadata (S3 key, file name, size,
   duration, error strings) — no report *payload*. Its PII exposure is low, but
   it is likewise unbounded. Same retention policy applies (§4).

## 1. Did #3972 / #3973 change what gets logged?

**No — not in the database.**

The two PRs touched a single file, `backend/crates/integrations/src/workflow_executor.rs`:

- `execute_send_email` (around line 387) and `execute_send_notification`
  (around line 424) previously logged recipients at `tracing::info!` and
  returned `{"sent": true, ...}` without delivering anything (a false success).
- They now parse the config, emit a `tracing::warn!`, and return
  `WorkflowExecutionError::ActionNotImplemented` (lines 395, ~430).

This `integrations` crate sits *below* `api-server` in the dependency graph and
has no delivery backend. The production automation path does **not** route
through it: `api-server`'s engine
(`backend/servers/api-server/src/services/automation_engine.rs`) imports only
`integrations::StorageService` (line 39) and implements its own
`execute_action` (line 849). So the executor the PRs changed never writes to
`workflow_automation_logs`.

The only logging delta is in application logs (stdout / log aggregator), not the
DB:

| | Before #3972/#3973 | After |
|---|---|---|
| Level | `tracing::info!` | `tracing::warn!` |
| Fields | recipients + subject/title, interpolated into the message | `recipients = ?to`, `subject = %subject` as structured fields |
| Return | `Ok({"sent": true})` | `Err(ActionNotImplemented)` |

Observation (minor, informational): recipient e-mail addresses
(`recipients = ?email_config.to`) are now logged at **WARN** rather than INFO in
that executor. WARN is more likely to survive log-level filtering and reach an
aggregator. However, this code path now errors out immediately and is not the
production delivery path, so the practical PII exposure from the change is
negligible. If the `integrations` executor is ever wired to a real backend,
drop the recipient list from that `warn!` (log a count, not the addresses).

## 2. What `workflow_automation_logs` actually stores (production path)

Schema — `backend/crates/db/migrations/00064_community_features.sql:383`:

| Column | Type | Content |
|--------|------|---------|
| `trigger_data` | JSONB | "What triggered this execution" |
| `actions_executed` | JSONB | "Results of each action" |
| `error_message` | TEXT | Per-run error summary |

Writers — `backend/crates/db/src/repositories/automation.rs`:
`start_log_in` (line 701) inserts `trigger_data`; `finish_log_in` (line 723)
updates `actions_executed` + `error_message`. (The non-tenant-scoped
`log_execution` / `complete_execution` at lines 210 / 229 are internal-only.)

The engine's `run_rule`
(`automation_engine.rs:695`) assembles these values:

- **`trigger_data`** is the raw trigger context, persisted as-is (plus an
  injected `rule` + `triggeredAt`), e.g. payment details
  (`payment.invoiceNumber`, `payment.balanceDue`, `payment.daysOverdue`) or
  fault details (`fault.title`, `fault.description`) — see the seeded templates
  in `00254_automation_engine.sql:34-60`. This can contain personal / financial
  data about residents and owners.
- **`actions_executed`** is the serialized `Vec<ActionOutcome>` (line 801).
  Each outcome's `output` is the action's return value. For the production
  actions in `execute_action`:
  - `send_email` → `Ok(json!({ "sent_to": sent, "failed": errors }))`
    (line 926) where **`sent_to` is the list of resolved recipient e-mail
    addresses** and `failed` embeds addresses in error strings.
  - `generate_report` → `output["sent_to"] = json!(sent)` (line 1154) — again
    resolved recipient e-mail addresses.
  - `send_notification` → `{ "recipients": <count>, "delivered": <count> }`
    (line 892) — counts only, no PII.
- **`error_message`** concatenates per-action errors (line 788); a failed
  `send_email` error carries `"<address>: <error>"`, so addresses can land here
  too.

**Net PII in the DB:** resolved recipient e-mail addresses (`actions_executed`,
`error_message`) and whatever personal/financial fields the trigger carried
(`trigger_data`), retained **forever**.

## 3. Retention: current state

A repository-wide search found **no** `DELETE`, TTL, partition-drop, cron, or
background job that prunes `workflow_automation_logs` or `report_executions`.
Rows are only ever removed by `ON DELETE CASCADE` when the parent
`workflow_automation_rules` / `report_schedules` row is deleted
(`00064_community_features.sql:384`,
`00162_create_report_schedules_executions.sql:84`). In normal operation rules
and schedules are long-lived, so the history grows unbounded for the life of the
tenant.

`report_executions` (`00162_create_report_schedules_executions.sql:82`) stores
`file_key`, `file_name`, `file_size`, `duration_ms`, `error_code/message/details`
— report *metadata*, not the report body (the body is the S3 object at
`file_key`). PII exposure is low (error strings only), but retention is likewise
unbounded.

## 4. Retention policy (defined here; DoD of the audit task)

Until an enforcement job exists (§5), this is the agreed target policy for the
automation / report-execution history tables:

| Table | Retain | Rationale |
|-------|--------|-----------|
| `workflow_automation_logs` | **90 days** from `started_at`, then hard-delete the row | Operational debugging and "why did this fire?" questions are answered within weeks; `trigger_data` + `actions_executed` carry resident/owner PII that should not accumulate indefinitely. Rule-level counters (`run_count`, `error_count`, `last_run_at`, `last_error` on `workflow_automation_rules`) survive the purge and preserve long-term stats. |
| `report_executions` | **180 days** from `started_at`, then hard-delete the row | Lower PII; schedule owners occasionally need a longer audit trail of what ran. The S3 objects referenced by `file_key` have their own lifecycle and are out of scope here. |

Principles:

- **Minimise PII at write time where cheap.** `send_email` / `generate_report`
  need not persist the full resolved address list in `actions_executed` — a
  recipient *count* plus a per-recipient success/failure flag keyed by user id
  (not raw e-mail) would satisfy the operational need with far less PII. This is
  the preferred long-term fix and should be weighed against the debugging value
  of the addresses.
- **Retention is a backstop, not a substitute** for the above.
- Deletion must be tenant-safe: run under the same RLS/tenant context the rows
  were written with, or as an explicitly cross-tenant maintenance job.

## 5. Recommended follow-up (enforcement ticket)

This note satisfies the audit DoD ("retention policy written in `docs/data/`").
Enforcement is a separate, larger backend change and should be ticketed:

- Add a maintenance background job (alongside the existing automation / report
  workers) that hard-deletes `workflow_automation_logs` older than 90 days and
  `report_executions` older than 180 days, batched and tenant-safe.
- Optionally, reduce PII written to `actions_executed` for `send_email` /
  `generate_report` (counts + user-id-keyed status instead of raw addresses).
- Add a regression test asserting rows past the window are purged and rows
  inside it are kept.

Owner: pm-data (schema / job) with pm-security review (PII classification).

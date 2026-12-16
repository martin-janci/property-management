# Fire-and-Forget Worker Supervision Audit — 2026-12-16

**Owner:** pm-scrum-master
**Trigger:** PR #4129 (merged 2026-12-14) routed the syndication drain worker
through `common::tasks::spawn_supervised` instead of a bare `tokio::spawn`.
The dispatch action asked: *now that one long-running worker is supervised,
enumerate every other background-task spawn site in the backend and confirm
each one either (a) uses the worker supervisor, or (b) has an explicit
rationale for why it does not.*
**Base commit:** `a0d532be0` (origin/dev HEAD at audit time)
**Scope:** `backend/` production source only — `api-server` + `reality-server`
and their shared crates. Test code (`**/tests/**`, `#[cfg(test)]`,
`#[tokio::test]`) is excluded from the findings but listed in Appendix B for
completeness. This is an **audit + documentation** change only; no worker code
is refactored here (see §5 for the follow-up).

---

## 1. What "supervised" means here

The supervisor introduced across #3995 (reality-server) and generalised into
`common::tasks::spawn_supervised` is for **long-running background worker
loops** — tasks of the shape `loop { ticker.tick().await; self.work().await; }`
that are spawned once at startup and whose `JoinHandle` `main.rs` deliberately
drops. For those, a bare `tokio::spawn` is a latent outage: a panic inside one
tick unwinds the task, the `JoinError` lands in the dropped handle, and the
worker is **silently dead for the rest of the process** — no log, no metric, no
restart. `spawn_supervised` runs the worker as a child task, catches the panic,
logs + counts it (`supervised_worker_panics_total`), and restarts the loop with
bounded 1s–30s exponential backoff.

Two thin adapters wrap it with the shared restart policy:

- `api-server`: `services::spawn_background_worker` (`services/worker.rs`)
- `reality-server`: `services::spawn_alert_worker` (`services/mod.rs`)

The supervisor applies to long-lived **loops**. It is deliberately **not**
applied to one-shot detached tasks (a single request- or event-triggered
`tokio::spawn` that runs once and returns): there is no loop to keep alive, a
panic kills only that one unit of work, and restarting a one-shot with the same
inputs would often just re-panic. Those sites are classified separately in §3
with their rationale.

---

## 2. Supervised long-running workers (compliant)

| Worker (span name) | Spawn site | Adapter |
|---|---|---|
| `api-server.syndication-drain` | `servers/api-server/src/services/syndication.rs:119` | `spawn_background_worker` (#4129) |
| `api-server.report-worker` | `servers/api-server/src/services/report_worker.rs:177` | `spawn_background_worker` |
| `api-server.automation-worker` | `servers/api-server/src/services/automation_engine.rs:1661` | `spawn_background_worker` |
| `bg.saved_search_alerts` | `servers/reality-server/src/services/saved_search_alerts.rs:127` | `spawn_alert_worker` |
| `bg.favorite_alerts` | `servers/reality-server/src/services/favorite_alerts.rs:67` | `spawn_alert_worker` |
| `bg.search_alert_drainer` | `servers/reality-server/src/services/search_alert_drainer.rs:324` | `spawn_alert_worker` |
| event-bus subscriber dispatch loop | `crates/integrations/src/event_bus.rs:286` | `spawn_supervised` (direct) |
| redis pub/sub forward loop (subscribe) | `crates/integrations/src/redis.rs:914` | `spawn_supervised` (direct) |
| redis pub/sub forward loop (psubscribe) | `crates/integrations/src/redis.rs:972` | `spawn_supervised` (direct) |

The supervisor's own internals (`crates/common/src/tasks.rs:119` and `:128`)
are the two `tokio::spawn` calls that *implement* supervision (the supervisor
task and its child worker task) — correct by construction.

---

## 3. Long-running workers NOT YET supervised — FINDINGS

These four are structurally identical to the syndication drain that #4129
fixed: each is a `.start()` method that does
`tokio::spawn(async move { loop { ticker.tick().await; self.work().await; } })`,
is wired once in `api-server`'s `main.rs` into a dropped `_*_handle`, and so a
panicking tick silently kills the worker for the process lifetime. **None has a
rationale for being unsupervised — this is a genuine gap, not a deliberate
exception.**

| Worker (span) | Spawn site | Wired in `main.rs` | Status |
|---|---|---|---|
| `bg.scheduler_tick` | `services/scheduler/mod.rs:307` | `main.rs:743` (`_scheduler_handle`) | **UNSUPERVISED** |
| `bg.push_fanout` | `services/push/worker.rs:227` | `main.rs:755` (`_push_fanout_handle`) | **UNSUPERVISED** |
| `bg.quiet_hours_drain` | `services/quiet_hours_drain.rs:125` | `main.rs:766` (`_quiet_hours_drain_handle`) | **UNSUPERVISED** |
| `bg.notification_digest` | `services/notification_digest.rs:265` | `main.rs:805` (`_notification_digest_handle`) | **UNSUPERVISED** |

**Disposition:** per the task's scope ("audit + document only; do NOT refactor
the workers"), these are recorded here as a named follow-up rather than fixed in
this PR. See §5.

---

## 4. One-shot fire-and-forget tasks (supervisor N/A — rationale recorded)

Each of these is a single detached `tokio::spawn` triggered per-request or
per-event. They are **not** loops, so the supervisor — whose job is to restart a
dead loop — does not apply. A panic kills only that one unit of work; each site
already keeps the panic off the request path and logs (never propagates) its own
errors. Rationale per site:

| Site | What it is | Why supervisor N/A |
|---|---|---|
| `services/notification_pipeline.rs:660` | persist delivery-analytics events, off the dispatch path | one-shot; failure is logged, never blocks delivery |
| `services/workflow_executor.rs:68` (`spawn_bounded`) | per-workflow execution, semaphore-bounded fan-out | one-shot per match; concurrency already bounded |
| `services/automation_engine.rs:623` (`emit`/`spawn_event`) | per-event rule dispatch | one-shot per event (the automation *worker loop* at :1661 is supervised) |
| `crates/integrations/src/event_bus.rs:309` | per-message handler dispatch | one-shot; nested inside the already-supervised subscriber loop; semaphore-bounded |
| `servers/reality-server/src/handlers/users/mod.rs:836` | password-reset email delivery | one-shot; detached deliberately for timing-safe (account-existence) response |
| `routes/layout/webhook.rs:205` & `:226` | layout-change webhook POST + analytics record | one-shot per webhook delivery |
| `routes/organizations/settings.rs:818` | background org data export (`?background=true`) | one-shot per export request |
| `routes/help.rs:304` | help-article view-count increment | one-shot; purely best-effort counter |
| `routes/integrations/sync.rs:835` | write calendar-sync error status | one-shot; best-effort status update |
| `services/oauth.rs:242` (`record_token_event`) | OAuth token-usage analytics write | one-shot; `None` when analytics disabled; errors logged only |
| `crates/db/src/tenant_context.rs:127` (`spawn_clear_context`) | best-effort RLS context clear from a `Drop` impl | one-shot; `clear_or_discard` already discards the connection on failure |

### 4b. `spawn_blocking` — CPU-bound, awaited inline (not fire-and-forget)

These offload CPU work to a blocking thread and are **awaited by the caller**,
so a panic surfaces synchronously as a `JoinError` rather than being swallowed.
They are not background workers and the supervisor does not apply:

- `services/auth.rs:152`, `:169` — argon2 password hash / verify
- `services/totp.rs:363`, `:394` — backup-code verify / generate
- `reality-server/src/handlers/users/mod.rs:206`, `:217` — password hash / verify
- `crates/tenant-ops/src/export.rs:95`, `restore.rs:57` — export tarball write / read

---

## 5. Follow-up (out of scope for this audit PR)

**Proposed follow-up task (pm-backend):** route the four unsupervised
long-running loops in §3 (`bg.scheduler_tick`, `bg.push_fanout`,
`bg.quiet_hours_drain`, `bg.notification_digest`) through
`services::spawn_background_worker`, mirroring #4129's syndication-drain change
— one behaviour-preserving PR, each `.start()` body wrapped so a panicking tick
is caught, counted (`supervised_worker_panics_total`), and the loop restarted.
TDD per #4129: a `supervised_<worker>_restarts_after_a_panicking_tick` regression
test that fails on a bare spawn and passes once supervised.

This audit PR makes **no** worker-code change; it only records the inventory and
the gap.

---

## Appendix A — method

```
rg -n "tokio::spawn\b|task::spawn|spawn_blocking|spawn_supervised" backend \
  --glob '*.rs' --glob '!**/tests/**'
```
followed by reading each site to classify it as (2) supervised loop,
(3) unsupervised loop, (4) one-shot, or (4b) awaited `spawn_blocking`, and by
confirming `main.rs` wiring for the §3 loops.

## Appendix B — excluded (test-only / out-of-scope binary)

- **Test-only** (inside `#[cfg(test)]` / `#[tokio::test]` / `tests/`):
  `crates/integrations/src/booking/mod.rs:158,167` (MockOtaServer),
  `reality-server/src/routes/price_map.rs:697`,
  `reality-server/src/state.rs:1611,1703`,
  `routes/voice_webhooks/oauth.rs:1169`,
  `routes/sso/tests.rs`, `crates/db/src/repositories/data_export_test.rs`, and
  all `**/tests/**` suites.
- **Out-of-scope binary:** `servers/deploy-server/` (`main.rs:105`,
  `infra/caddy.rs:640,778,909`) is a separate ops/deploy binary, not
  `api-server`/`reality-server`; its tasks are one-shot server/proxy tasks.
  Noted but excluded from the two-server supervision scope.

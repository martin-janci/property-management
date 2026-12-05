# Backend - CLAUDE.md

> **Parent:** See root `CLAUDE.md` for namespace and architecture.

## Overview

Rust backend with Axum framework. Contains two servers sharing common crates.

## Servers

| Server | Port | Purpose |
|--------|------|---------|
| api-server | 8080 | Property Management API |
| reality-server | 8081 | Reality Portal public API |

## Quick Commands

```bash
# Build all
cargo build

# Build release
cargo build --release

# Run api-server
cargo run -p api-server

# Run reality-server
cargo run -p reality-server

# Run tests
cargo test --workspace

# Format
cargo fmt --all

# Lint
cargo clippy --workspace -- -D warnings

# Check
cargo check --workspace
```

## Workspace Structure

```
backend/
├── Cargo.toml           # Workspace root
├── crates/              # Shared libraries (see crates/CLAUDE.md)
│   ├── common/
│   ├── api-core/
│   ├── db/
│   └── integrations/
└── servers/             # Backend servers (see servers/CLAUDE.md)
    ├── api-server/
    └── reality-server/
```

## Dependencies

Key workspace dependencies:
- `axum` - Web framework
- `tokio` - Async runtime
- `sqlx` - Database
- `utoipa` - OpenAPI generation
- `serde` - Serialization
- `tracing` - Logging

## Environment Variables

| Variable | Required | Description |
|----------|----------|-------------|
| `DATABASE_URL` | Yes | PostgreSQL connection string |
| `JWT_SECRET` | Yes | Secret key for JWT signing (min 32 chars) |
| `RUST_LOG` | No | Log level (default: info) |
| `CORS_ALLOWED_ORIGINS` | No | Comma-separated list of allowed CORS origins |
| `API_BASE_URL` | If creating integration portal connections | Public base URL of api-server used to build the outbound portal webhook callback URL handed to the external provider when creating a portal connection (`POST /api/v1/integrations/organizations/{org_id}/portals`). Any trailing slash is trimmed before the `/api/v1/integrations/webhooks/portal/{connection_id}` path is appended. **Fails closed (500 `CONFIG_ERROR`) when unset or empty** — the server refuses to issue a webhook URL on a placeholder/example domain, because an operator-unowned host silently breaks inbound webhooks and, if registered by a third party, could receive real HMAC-signed tenant payloads. See `resolve_webhook_base_url` in `routes/integrations/install.rs`. |
| `PORTAL_WEBHOOK_SECRET` | If receiving integration-connection portal webhooks | HMAC secret for the inbound portal webhook receiver at `/api/v1/integrations/webhooks/portal/{connection_id}`. Signature (`X-Webhook-Signature`, hex HMAC-SHA256, optionally `sha256=`-prefixed) is computed over `"{X-Webhook-Timestamp}.{body}"` — senders MUST send `X-Webhook-Timestamp` (unix seconds); deliveries outside ±300s are rejected `401 INVALID_SIGNATURE` (replay defense, gap 83-3). Fails closed (500 `CONFIG_ERROR`) when unset. See `docs/api/portal-webhook-signing.md`. |
| `AIRBNB_WEBHOOK_SECRET` | If receiving Airbnb webhooks | HMAC secret for the inbound Airbnb webhook receiver; fails closed (500 `NOT_CONFIGURED`) when unset |
| `STRIPE_WEBHOOK_SECRET` | If receiving Stripe webhooks | Signing secret for the Stripe payment-confirmation webhook receiver; fails closed (503 `NOT_CONFIGURED`) when unset |
| `REALITY_PORTAL_WEBHOOK_SECRET` | If receiving reality-portal webhooks | Per-portal HMAC secret for `/api/v1/webhooks/portals/reality-portal/...`; **distinct from `PORTAL_WEBHOOK_SECRET`** — this family backs the per-portal receiver in `routes/portal_webhooks.rs`, not the integration-connection receiver. Signature is base64 HMAC-SHA256. Replay protection (issue #2330) is **accept-both**: senders that include `X-Webhook-Timestamp` are verified over `"{timestamp}.{body}"` with a ±300s window; legacy body-only signatures are still accepted (with a deprecation warning) until senders migrate. Fails closed (`401`) when unset. |
| `SREALITY_WEBHOOK_SECRET` | If receiving Sreality webhooks | Per-portal HMAC secret for `/api/v1/webhooks/portals/sreality/...`; same family as above |
| `BEZREALITKY_WEBHOOK_SECRET` | If receiving Bezrealitky webhooks | Per-portal HMAC secret for `/api/v1/webhooks/portals/bezrealitky/...`; same family as above |
| `NEHNUTELNOSTI_WEBHOOK_SECRET` | If receiving Nehnutelnosti webhooks | Per-portal HMAC secret for `/api/v1/webhooks/portals/nehnutelnosti/...`; same family as above |
| `REPORT_WORKER_ENABLED` | No | `false` disables the report worker that turns pending scheduled executions and queued export jobs into files (default on). Needs S3 storage configured; without it executions fail with `STORAGE_NOT_CONFIGURED` and small exports are generated inline. |
| `REPORT_WORKER_INTERVAL_SECS` | No | Report worker poll interval (default 30) |
| `AUTOMATION_WORKER_ENABLED` | No | `false` disables the automation worker (scheduled rules, condition checks, delayed actions); event-triggered rules still run from the request path (default on) |
| `AUTOMATION_WORKER_INTERVAL_SECS` | No | Automation worker poll interval for due scheduled rules and delayed actions (default 60) |
| `AUTOMATION_CONDITION_INTERVAL_SECS` | No | How often condition rules re-evaluate open faults / unpaid invoices (default 900) |

```bash
# Required
DATABASE_URL=postgres://user:pass@localhost:5432/ppt
JWT_SECRET=your-secure-random-secret-key-min-32-chars

# Optional
RUST_LOG=debug
CORS_ALLOWED_ORIGINS=https://example.com,https://api.example.com
```

### Background Worker Supervision (contract)

Every long-running background worker (report worker, automation worker, push
fanout, quiet-hours/digest/syndication drains, …) runs a detached poll loop
whose `JoinHandle` `main.rs` drops. A bare `tokio::spawn(loop { … })` is
**unsupervised**: a panic inside one poll iteration silently kills the worker
for the rest of the process — no log, no metric, no restart — so a single bad
row can take a whole subsystem offline until the next deploy.

Rules for every **new worker route**:

1. Spawn through `services::spawn_supervised_worker(name, make_future)` (a thin
   adapter over `common::tasks::spawn_supervised`), never a bare
   `tokio::spawn(loop { … })`. The factory is re-invoked per attempt, so capture
   `Arc` / cloneable state and rebuild the loop future each call. A panic is then
   caught, logged at `error`, counted via `supervised_worker_panics_total`, and
   the loop restarted after a bounded backoff.
2. Ship a supervision contract test: add one
   `worker_supervision_contract!(…)` line in
   `servers/api-server/tests/worker_supervision_contract_tests.rs` for the
   worker's spawn adapter. This is required — it is the regression guard that a
   worker's panics surface instead of being swallowed.

### CORS Configuration

Both servers support configurable CORS origins via the `CORS_ALLOWED_ORIGINS` environment variable.

**Format:** Comma-separated list of origins (e.g., `https://example.com,https://api.example.com`)

**Default origins (if not set):**

| Server | Default Origins |
|--------|-----------------|
| api-server | localhost:3000, localhost:3001, localhost:8080, localhost:8081, ppt.three-two-bit.com, reality.three-two-bit.com |
| reality-server | localhost:3000, localhost:3001, localhost:8080, localhost:8081, ppt.three-two-bit.com, reality.three-two-bit.com, reality-portal.sk, reality-portal.cz, reality-portal.eu |

> **Security:** `JWT_SECRET` has no fallback. Server will fail to authenticate requests if not set.

# Quarantine Burn-Down — Weekly Slice Plan (deadline 2027-02-19)

Owner role: **pm-qa** (coordination). Per-batch owners: **pm-backend**, **pm-devops**, **pm-security**.
Status: **plan** — published 2026-12-04, scheduled to run 2026-12-12 … 2027-02-19.

This plan slices the grandfathered quarantine backlog
(see [`docs/quarantine-policy.md`](../../quarantine-policy.md), rollout note 2026-11-21)
into concrete weekly batches so every row is fixed-and-released, re-triaged, or
moved to the gated integration lane **before the shared `due=2027-02-19`
deadline** — the date on which [`quarantine-age-gate.yml`](../../../.github/workflows/quarantine-age-gate.yml)
starts failing CI for any row still ignored.

## Scope

| Owner track | Rows | Nature |
| --- | ---: | --- |
| pm-backend | 190 | DB/schema/seed-gated suites (`--ignored`, needs Postgres + migrations) |
| pm-devops | 6 | Infra-gated (Redis / docker / MinIO) → move to the gated integration lane |
| pm-security | 2 | MFA rate-limit / recovery-code concurrency (`admin_mfa_recovery`, `mfa_e2e`) |
| **Total** | **198** | shared `due=2027-02-19` |

> **Snapshot reconciliation.** The live registry
> [`.github/quarantine/registry.toml`](../../../.github/quarantine/registry.toml)
> holds 189 rows as of 2026-12-11 (187 `pm-backend` + 2 `pm-security`); the 6
> `pm-devops` infra-gated tests are tracked outside the registry (they carry no
> `#[ignore]` row once self-gated — see policy §"Resolving infra-gated tests").
> The pm-backend count (187 live vs 190 planned) drifts ±a few as the census is
> regenerated; the Week-10 buffer absorbs this. Re-run
> `python3 .github/workflows/scripts/check-quarantine-age.py --census` at the
> start of each week to re-confirm counts before cutting that week's batch.

## Cadence and the capacity finding

Ten Friday-ending delivery weeks remain (2026-12-12 → 2027-02-19). Two of them
(W2 2026-12-19…25 and W3 2026-12-26…01-01) are holiday-reduced.

The stated nominal of **≈17 rows/week is not sufficient** to clear 198 rows in a
ten-week window that contains two reduced weeks: 17 × 10 = 170, leaving ~28 rows
short. This plan therefore runs the working weeks (W4–W10) as a **surge at
~18–24 rows/week** so the full backlog lands by the deadline, and reserves W10 as
a cleanup-and-re-triage buffer.

**Fallback if the surge is not funded:** hold the ≈17/week nominal, clear ~170
rows, and for the ~28 that slip, apply the policy's re-triage rule — a fresh
reason plus a new `due` within 90 days — rather than a silent bump. Repeated
bumps on the same suite escalate to the owning `pm-*` role.

## Weekly slices

Batches are whole test **suites** wherever possible, so each batch is one review-
able PR per suite and no file is split across weeks. Backend row counts are the
authoritative per-file census counts; security/devops tracks run in parallel.

| Week | Window | Backend | +Devops | +Security | Batches (suite → rows) |
| --- | --- | ---: | ---: | ---: | --- |
| W1 | 12-12…12-18 | 18 | 6 | 2 | `documents_forms_happy_path` (18); **devops:** 6 infra-gated → gated lane; **security:** `admin_mfa_recovery` (1) + `mfa_e2e::test_mfa_verify_rate_limited` (1) |
| W2 | 12-19…12-25 | 8 | — | — | `faults_workflow_happy_path` (7) + `agency_domain_cache` (1) — holiday-reduced |
| W3 | 12-26…01-01 | 8 | — | — | `disputes_happy_path` (5) + `automation_auth` (1) + `auth_partial_backfill_batch1` (1) + `push_token` (1) — holiday-reduced |
| W4 | 01-02…01-08 | 18 | — | — | `marketplace_ecosystem_backfill_batch3` (16) + `workflow_cross_tenant_idor` (1) + `admin_mfa_recovery` backend row (1) |
| W5 | 01-09…01-15 | 24 | — | — | `legal_notices_audit` (15) + `rls_penetration_tests` (9) |
| W6 | 01-16…01-22 | 24 | — | — | `integrations_marketplace_reviews` (15) + `integrations_batch4` (9) |
| W7 | 01-23…01-29 | 22 | — | — | `signatures_legal_docs` (14) + `rentals_core_backfill_batch2` (8) |
| W8 | 01-30…02-05 | 23 | — | — | `repository_tests` (13) + `rls_smoke_tests` (4) + `rls_listings_global_context` (4) + `integration.rs` (2) |
| W9 | 02-06…02-12 | 24 | — | — | `announcement_tests` (11) + `automation_workflow_batch3` (4) + `announcement_comments_rls` (3) + `portal_user_merge` (3) + `ai_auth` (3) |
| W10 | 02-13…02-19 | 18 | — | — | **Tail + buffer:** `token_scope` (3) + `caddy_ask` (3) + `analytics_portfolio_success` (3) + `package_visitor_happy_path` (2) + `notification_prefs_granular` (2) + `messaging_attachments_authz` (2) + `compliance_wave1b` (2) + `oauth_integration/admin_analytics` (1); plus re-triage of any W1–W9 slips |

**Totals:** backend 187 (+3 census buffer in W10 → planned 190), devops 6, security 2 = **198**.

## Per-track execution notes

### pm-backend (190)
Nearly all rows are `requires Postgres / migrations / test_pool; run with
--ignored`. The fix for a batch is: stand the suite up against a seeded test DB,
make it green, delete its `#[ignore]` and its registry row. Run the batch with
`cargo test -p <crate> -- --ignored` (RLS suites serially:
`--ignored --test-threads=1`). Schedule the RLS suites (`rls_penetration_tests`,
`rls_smoke_tests`, `rls_listings_global_context`, `announcement_comments_rls`)
alongside pm-security review since they exercise tenant isolation.

### pm-devops (6) — front-loaded to W1
These are infra-gated only (Redis / docker / MinIO). Per policy §"Resolving
infra-gated tests", do **not** bump `due`: drop the `#[ignore]` via a runtime
env self-gate (test no-ops when the infra env var is unset) or a cargo feature
gate (`required-features`), so each test leaves the registry entirely and runs
in its CI lane (`backend.yml` Redis lane / deploy-server docker lane). Clearing
this track first removes six rows with near-zero fix risk.

### pm-security (2) — W1 with the backend MFA batch
`admin_mfa_recovery::concurrent_double_consume_skipped` (recovery-code
double-consume) and `mfa_e2e::test_mfa_verify_rate_limited` (BIT-440 workspace
hostage). Both need a seeded DB; pair the fix with a security review of the
rate-limit / TOCTOU behaviour rather than a mechanical un-ignore.

## Weekly ritual (pm-qa)

1. Monday: `--census` re-count; confirm the week's suites still match the batch.
2. Cut one PR per suite (`feat`/`fix`/`test` scope per CLAUDE.md), remove the
   `#[ignore]` + registry row, prove green.
3. Friday: run `python3 .github/workflows/scripts/check-quarantine-age.py`
   locally; report burned vs planned; flag any slip for W10 re-triage.
4. On a genuine blocker, re-triage with a fresh reason + a new `due` within 90
   days — never a silent bump.

## Exit criterion

By 2027-02-19 the registry carries **zero** rows with `due=2027-02-19` that are
still `#[ignore]`d: each is released (fixed + row deleted), moved to the gated
integration lane, or re-triaged with a justified new deadline inside 90 days so
`quarantine-age-gate.yml` stays green.

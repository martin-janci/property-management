# Project state — 2026-11-29

## Exec summary

Delivery sprint CLOSED 2026-11-21 with all 49 stories done across 13 epics. The
Hardening & Refactor sprint is in week 2. **33 PRs merged on `dev`** since the
last run (#3891–#3925), overwhelmingly dispatcher-driven `code-review-*`,
`churn-hotspot-*`, and `pm-*` process PRs; the one substantive application fix
is **#3900** (`API_BASE_URL` fail-closed for portal webhook URLs). No sprint
counter advanced: `modules-under-watch` 0/6, `release-248-quarantine-burndown`
3/201 (registry at 198 rows), `mobile-native-backlog` 0/4 (blocked on
pm-devops cloud-runner, #2652/#2966).

## Active sprint

- **Name:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- **Started:** 2026-11-21
- **Workstreams:**
  - `modules-under-watch` — 0/6 (in-progress; no watch module split yet)
  - `release-248-quarantine-burndown` — 3/201 (in-progress, due 2027-02-19 — ~17 rows/week needed)
  - `mobile-native-backlog` — 0/4 (blocked on pm-devops cloud-runner, #2652/#2966)

## Shipped since last run (33 PRs, #3891–#3925)

- **Real fix** — #3900 `fix(api-server)`: fail-closed when `API_BASE_URL` unset for portal webhook URL (security + correctness).
- **Follow-up fix** — #3911 `gh-issue-3909`: nil-id notification-group retention enforced; cohort metric no longer constant.
- **Error-leak sanitation sweep** — #3893, #3908 (listings.rs), #3896, #3907 (reality-server /readiness + PM-API client), #3921, #3922 (reality-web comparison), #3918 (AML threshold).
- **Routing/UI robustness** — #3895 (null-dispute crash), #3899 (messaging + community auth-guard tests), #3923 (comparison NaN rendering), #3919 (required FormRenderer fields), #3929–#3931 (open: portfolio noop click, AI-chat mutation err, price-map DoS).
- **i18n sweep** — #3891, #3892, #3894, #3917, #3912, #3916 (open).
- **Hotspot splits (behaviour-preserving)** — #3924 (notification.rs nil-id helpers), #3915 (accounting.rs matcher currency guard), #3914 (AuthContext.tsx shared token refresh helper).
- **PM process** — #3904, #3905, #3897, #3898, #3910, #3903, #3902, #3901 — stale-PR triage, quarantine burn-down plan, hardening-PR→counter mapping, burn-down-series schema, RLS-before-verify audit, canonicalize-management.sh.

## What's next (top 5)

1. **high** — Split `routes/listings.rs` (625 churn, new hotspot) and `services/notification.rs` (508 churn, runs_seen=2) with regression tests (pm-backend).
2. **high** — Decompose one watch module (routes/financial.rs or reports/mod.rs) to move modules-under-watch counter (pm-tech-lead).
3. **high** — Quarantine burn-down: gated integration lane for `#[ignore]` tests; ~17 rows/week to hit 0 by 2027-02-19 (pm-backend).
4. **high** — Unblock KMP cloud-runner builds (#2652, #2966); pair each mobile-native stub with a jvmTest contract test (pm-devops).
5. **high** — Add `API_BASE_URL` to `backend/CLAUDE.md` env table + `backend/.env.example` as required — #3900 fails closed with 500 CONFIG_ERROR (pm-integration → pm-devops).

## Role focus today

- pm-scrum-master (always-on)
- pm-integration (daily rotation, index 7 → wraps next to pm-tech-lead)

## Role summaries (this run)

- **pm-scrum-master** — 33 PRs merged, sprint counters flat; next-ups: split hot files, decompose a watch module, burn quarantine.
- **pm-integration** — #3900 fail-closed verified; docs/env.example drift flagged; 5 downstream contract checks queued for #3907/#3896/#3911/#3925.

## Blockers

- `mobile-native-backlog` (4 items) — KMP cloud runner down (#2652, #2966).
- Stalled PRs #2555, #2559 (123d) — ACC features awaiting pm-product.
- Dependabot PRs #3443, #3444, #3446–#3449, #3634, #3829–#3833 — unmerged.

## Coverage upkeep

- `coverage.json`: `scan_kind=upkeep`; `coverage_cursor.next_index` advanced 0 → 1 (epic-10a → epic-10b next run); epic-10a all stories still `done`.
- `screen_gaps`: see `coverage.json` (`orphan_epics`, `orphan_screens`, `missing_use_cases`).

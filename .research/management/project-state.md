# Project state — 2026-11-30

## Exec summary

Sprint counters flat for a second consecutive run: `modules-under-watch` 0/6, `release-248-quarantine-burndown` 3/201, `mobile-native-backlog` 0/4 (blocked on #2652/#2966). **31 PRs merged on `dev`** since the last run (#3926–#3968 range, plus #3972 still draft), all dispatcher-driven `code-review-*` or `pm-*` process work — no feature-story merges this run. Three issues closed (#3940 readiness-error sanitation, #3941 helpcenter i18n stalled-PR, #3963 cargo-deny ignore).

## Active sprint

- **Name:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- **Started:** 2026-11-21 (week 2)
- **Workstreams:**
  - `modules-under-watch` — 0/6 (in-progress; no watch module split landed yet)
  - `release-248-quarantine-burndown` — 3/201 (in-progress, due 2027-02-19 — pace well below 17 rows/week)
  - `mobile-native-backlog` — 0/4 (blocked on pm-devops cloud-runner, #2652/#2966)

## Shipped since last run (31 PRs merged, range #3926–#3968)

- **Follow-up fix** — #3942 `gh-issue-3940`: sanitize api-server `/readiness` DB/Redis error leak (mirrors the reality-server fix in #3896).
- **Follow-up fix** — #3944 `gh-issue-3941`: Help Center FAQ + category i18n re-impl of #3916 (resolves the stalled-PR).
- **Advisory unblock** — #3968 `gh-issue-3963`: ignore unreachable curve25519-dalek RUSTSEC-2026-0620 in deny.toml — unblocks cargo-deny on all backend PRs.
- **Functional wiring** — #3964 `code-review-mobile-rn-voice-module-unwired`: wire voice assistant into the mobile app.
- #3957 `code-review-mobile-rn-qrscan-no-consumer-no-camera`: wire QR scan to consumer + camera-permission handling.
- #3966 `code-review-ppt-web-core-financial-routes-unguarded`: lock in manager-role gate on financial list routes (test-only diff).
- **Hotspot characterization** — #3954 `refactor-authcontext-tsx-hotspot`: characterize AuthContext login/logout/biometric behaviour.
- **PR followup salvage** — #3971 `code-review-api-core-accounting-currency-blind-match` (open draft, dispatcher salvage after 4 stale→failed).
- #3972 `code-review-api-core-workflow-email-noop-success` (open draft, workflow send_email false-success guard).
- ~20 more `code-review-*` / `pm-*` / `dx(infra)` hardening PRs (#3943 reproducible builds, #3946 notification retention contract, #3947–#3955 mobile+ppt-web review characterization, etc.).

## What's next (top 5)

1. **high** — Promote `refactor-listings-rs-hotspot` + `refactor-notification-rs-hotspot` to score ≥3 and write split plans (pm-tech-lead).
2. **high** — Decompose one `modules-under-watch` candidate to tick the counter 0→1/6 (pm-tech-lead / pm-backend).
3. **high** — Unblock KMP + swagger-ui cloud-runner egress (#2652 + #2966); unblocks `mobile-native-backlog` (pm-devops).
4. **medium** — Draft-PR surge audit: 11 open drafts, 5 in last 2h — confirm dispatcher isn't in a verdict=changes retry loop (pm-tech-lead).
5. **medium** — `release-248` burn-down — ~17 rows/week to hit 0 by 2027-02-19; currently 3/201 (pm-backend).

## Role focus today

- pm-scrum-master (always-on)
- pm-tech-lead (daily rotation, index 0 → wraps next to pm-backend)

## Role summaries (this run)

- **pm-scrum-master** — 31 PRs merged, sprint counters flat; next-ups: promote hotspot-refactor plans, decompose a watch module, draft-PR surge audit.
- **pm-tech-lead** — Structural debt accumulating: two mid-tier hot files patched iteratively without decomposition commitment; KMP cloud-runner outage persists; draft-PR backlog growing.

## Blockers

- `mobile-native-backlog` (4 items) — KMP cloud runner down (#2652, #2966), 90+ days.
- Stalled PRs #2555, #2559 (123d) — ACC features awaiting pm-product (seen signals, no re-score).
- Dependabot PRs #3443, #3444, #3446–#3449, #3634, #3829–#3833 — unmerged, 17+ days.
- Action-list buffer saturated by stale duplicate rows (5 "unblock KMP" variants in the top-5 by priority ranking) — dedupe pass needed on next scan.

## Coverage upkeep

- `coverage.json`: `scan_kind=upkeep`; `coverage_cursor.next_index` advanced 1 → 2 (epic-10b → epic-6 next run); epic-10b all 7 stories still `done`.
- `screen_gaps`: unchanged (see `coverage.json`).

# PPT Project State — 2026-12-12

<sub>Generated: 2026-12-12T00:00:00Z. Canonical sources: `sprint-status.yaml`, `coverage.json`, `action-list.json`.</sub>

## Executive summary

The delivery sprint (Epic 6/7A/8A/10A/10B/80/79/82/84/85/9) remains **done** (closed 2026-11-21). Active work is the Hardening & Refactor sprint across three tracks: (1) modules-under-watch refactor (**2/6** done; first SSO seam carved this cycle via #4053 role-mapping extract, counter stays 2/6 until sso.rs is fully decomposed), (2) release-248 quarantine burn-down (**3/201** done — 198 rows remain, 69 days to the 2027-02-19 deadline; weekly slice plan now published via #4057), (3) mobile-native KMP backlog (**0/4**, still blocked on cloud-runner egress).

This cycle landed 17 PRs: a mobile test-gap burn-down (#4063 sync components, #4047 AnnouncementDetailScreen), a QR-scanner silent-no-op fix (#4062), a webhook SSRF hardening (#4060), the vitest 4→5 workspace bump (#4054), a reality→PM client retry hardening (#4055), the portfolio KPI metric catalog (#4056), the quarantine weekly slice plan (#4057), the fix-to-test map for PR #3985 (#4058) — and the first SSO seam carve (#4053).

## Sprint progress

- **Active sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog (started 2026-11-21)
- **Tracks completed:** 0/3
- **Workstreams:**
  - modules-under-watch — 2/6 (vote ✓, reports ✓; sso has its first seam carved via #4053 but stays in-progress; financial / lease / llm_document remain)
  - release-248-quarantine-burndown — 3/201 (owner split pm-backend 190 / pm-devops 6 / pm-security 2 — live registry snapshot 189)
  - mobile-native-backlog — 0/4, blocked

## Shipped since last run

- **#4063** code-review-mobile-rn-sync-components: unit tests for offline-sync UI components (30 new jest cases)
- **#4062** gh-issue-4033: wire QR `contact` + `building_access` scan consumers (no silent no-op)
- **#4060** gh-issue-4050: harden webhook-test SSRF guard in subscriptions.rs (fail closed)
- **#4058** pm-qa 3985-fix-to-test-map (52 fixes mapped; 15 covered, 35 P1 back-fill queued)
- **#4057** pm-qa quarantine weekly slice plan (10-wk burn-down to 2027-02-19)
- **#4056** pm-data portfolio-metric-catalog + trends currency NOT NULL
- **#4055** pm-integration reality→PM client bounded retries on health probe
- **#4054** pm-frontend vitest 4.1.11 → 5.1.2 across workspace
- **#4053** pm-scrum-master SSO decomposition: extract role-mapping into sso/roles.rs (first seam)
- **#4052** pm-backend 00252 duplicate-migration repair runbook
- plus 7 lower-impact merges (worker-supervision-sprint-status, migration-prefix CI gate, NFC validFrom lower bound, MoreMenu locale, shared reality-web ErrorState, etc.)

## What's next (top 5)

1. [high] **Back-fill the 35 untested P1 regression tests** from docs/validation/fix-to-test-map-pr-3985.md — authz → payments → OAuth clusters, one PR each — owner: pm-qa
2. [high] **Launch W1 of the quarantine weekly slice plan** (pm-devops 6 self-gated + pm-security 2 RLS rows front-loaded) — owner: pm-qa + pm-devops
3. [high] **Smoke dev base CI** after PR #4052 (00252 migration repair) merges — observe one green run of backend.yml + frontend.yml + mobile-native.yml before re-opening the approved-queue rebase chain — owner: pm-qa
4. [high] **Continue SSO decomposition** — second/third seam carves on routes/sso.rs after #4053 role-mapping extract — owner: pm-backend
5. [medium] **Add scanConsumer per-payload contract test** — iterate every QR variant to pin "no optional consumer ⇒ unhandled, no persist, error buzz" ahead of the NFC credential issuance flow — owner: pm-qa

## Blockers

- **Mobile-native-kmp track 3** — blocked on cloud-runner KMP + swagger-ui egress (#2652, #2966); no concrete owner-and-date yet; owner: pm-devops
- **Stalled-pr follow-up issue #4034** — PR #3987 sprint-status counter PR carries a non-mechanical conflict past the quarantine SLA; owner: pm-backend
- **Dev base CI red** — 00252 duplicate migration + yanked crate; mitigation PR #4052 open as a repair runbook; owner: pm-backend

## Role focus today

**pm-qa, pm-scrum-master**

- **pm-qa:** P1 regression-test back-fill from the #3985 map; W1 quarantine burn-down launch; dev-base-green gating; scanConsumer contract test; dispositions on pm-qa-confirm-non-kmp and worker-supervision contract test.
- **pm-scrum-master:** Record the SSO roles.rs extraction in sprint-status without flipping the counter; shepherd the mobile RN test-add dividend into a Track 1 narrative; keep the rebase-merge cadence tight once dev base is green.

## Coverage

49 stories, all **done**. Scan kind: upkeep (2026-12-12). Epic rechecked this cycle: **epic-9** (coverage_cursor advanced from 12 → 0).

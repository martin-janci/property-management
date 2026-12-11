# PPT Project State — 2026-12-11

<sub>Generated: 2026-12-11T04:13:15Z. Canonical sources: `sprint-status.yaml`, `coverage.json`, `action-list.json`.</sub>

## Executive summary

The delivery sprint (Epic 6/7A/8A/10A/10B/80/79/82/84/85/9) is **done** (closed 2026-11-21). Active work is the Hardening & Refactor sprint along three tracks: (1) modules-under-watch refactor (**2/6** done), (2) release-248 quarantine burn-down (**3/201** done — 198 rows remain, due 2027-02-19), (3) mobile-native KMP backlog (**0/4**, blocked on cloud-runner egress).

This cycle's dev-wide blocker — cargo-deny red on all backend PRs from yanked crates + serde_json advisories — was cleared by **#4041** (lockfile-only bump), and three previously-approved PRs (**#4000**, **#4010**, **#4015**) landed via the dispatcher fast-path right after.

## Sprint progress

- **Active sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog (started 2026-11-21)
- **Tracks completed:** 0/3
- **Workstreams:**
  - modules-under-watch — 2/6 (vote ✓, reports ✓; sso / financial / lease / llm_document remain)
  - release-248-quarantine-burndown — 3/201 (owner split pm-backend 190 / pm-devops 6 / pm-security 2)
  - mobile-native-backlog — 0/4, blocked

## Shipped since last run

- **#4041** fix(backend): bump serde/serde_json/pin-project-lite to clear cargo-deny advisories
- **#4000** refactor(reality-server): lift sso.rs in-file tests into sso/tests.rs
- **#4010** code-review: release RLS connection on every voice-OAuth linking path
- **#4015** pm-scrum-master: supervise report/automation workers (#3794 follow-up)

## What's next (top 5)

1. [high] **Rebase & merge approved PR queue** post-cargo-deny-green: #4013, #4016 — owner: pm-backend
2. [high] **Resume vitest 4→5 triage** (#3447) against ^4.1.11 pins in ppt-web / admin-web / reality-web / accounting-web — owner: pm-frontend
3. [high] **Mark #4035 ready-for-review** (nightly cargo-deny issue-opener) as regression gate — owner: pm-scrum-master
4. [medium] **Resolve stalled-pr follow-up #4034** (PR #3987 sprint-status counter quarantine SLA) — owner: pm-backend
5. [medium] **Continue modules-under-watch decomposition: sso/mod.rs** (test-lift in #4000 paved the way) — owner: pm-backend

## Blockers

- Mobile-native-kmp track 3 — blocked on cloud-runner KMP + swagger-ui egress (#2652, #2966); owner: pm-devops
- Stalled-pr follow-up issue #4034 — quarantine SLA for PR #3987; owner: pm-backend

## Role focus today

**pm-scrum-master, pm-frontend**

- **pm-scrum-master:** Rebase/merge approved queue; resolve #4034; unblock cloud-runner KMP; land #4035 as cargo-deny regression gate; continue modules-under-watch
- **pm-frontend:** Resume vitest 4→5 triage; close mobile RN test-gap code-review items (sync components, AnnouncementDetailScreen)

## Coverage

49 stories, all **done**. Scan kind: upkeep (2026-12-11). Epic rechecked this cycle: **epic-8a** (Basic Notification Preferences).

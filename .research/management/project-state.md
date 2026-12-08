# Project state — 2026-12-08

## Exec summary

Zero code merged in the last ~24h. The merge pipeline is **wedged on
cargo-deny red** — `serde_json` advisories + yanked
`pin-project-lite 0.2.17` fail every open backend PR independently of
diff, compounding yesterday's duplicate-migration 00252 collision. This
is tracked in **issue #4026** (new today). The dispatcher claimed 0
tasks this cycle — six approved review-state PRs (#4000, #4002, #4010,
#4013, #4015, #4016) are all red on cargo-deny; even the fix PRs #4024
and #4025 are blocked by the same gate.

Secondary: PR **#4010** (voice-webhook RLS no-release-on-error) remains
the next security gate — approved, cannot merge. Pm-integration role
analysis today adds four voice-OAuth integration risks (RLS release
gap, utoipa contract drift, refresh-rotation loss, per-process rate
limiter) plus a new api-core security finding from Phase 1.5
(`EmailTransport::Log` leaks token URLs on prod log-aggregator paths
whenever SMTP init fails).

## Sprint progress

- Sprint: **Hardening & Refactor — Modules Under Watch, release-248
  Quarantine Burn-down, Mobile-native Backlog** (day ~18; delivery sprint
  closed 2026-11-21)
- Workstreams:
  - **modules-under-watch** in-progress — 2/6 (reports, vote shipped;
    sso / financial / lease / llm_document remain)
  - **release-248-quarantine-burndown** in-progress — 3/201 recorded;
    198 remaining (pm-backend 190, pm-devops 6, pm-security 2);
    deadline 2027-02-19 (**~73 days**)
  - **mobile-native-backlog** nominally **blocked 0/4** — disposition
    drift still open (#2652 + #2966 closed on GitHub; sprint-status
    still `blocked`); pm-devops owns
- Workstreams rollup: 0/3 done

## Shipped since last run

- **Nothing merged** since 2026-12-07T04:15Z. 7 commits on `dev` this
  window were all `.research/` dispatcher chore commits. Open CI-fix
  PRs #4018 / #4019 / #4024 / #4025 have accumulated without landing.

## What's next (top 5 from roadmap)

1. **Unblock cargo-deny gate (#4026)** — `cargo update -p serde_json
   -p pin-project-lite` + commit regen'd `Cargo.lock`; if no patched
   serde_json is published, evaluate a scoped time-boxed advisory
   ignore in `backend/deny.toml` (pm-security approval).
2. **Review + merge the stacked CI-fix PRs in order:** #4024, then
   #4025, then #4019 / #4018. Rebase each after the cargo-deny fix.
3. **Shepherd #4010 (voice-webhook RLS release)** through as the
   first security-critical merge after CI is green.
4. **Triage pm-* delivery PRs** #4016, #4015, #4013 and the quarantined
   #3987 (sprint-status counters) — merge or close with reason.
5. **Restart Track-1 decomposition** (sso / financial / lease /
   llm_document, one PR per module) + the 2 pm-security quarantine
   items once CI is green.

## Blockers

- **CI wedge / cargo-deny red (#4026)** — critical; `serde_json`
  RUSTSEC advisories + yanked `pin-project-lite 0.2.17` fail every
  backend PR including the fixes. Owner: **pm-devops** (+ pm-security
  if advisory-ignore route).
- **Mobile-native KMP (Track 3, 4 stories)** — high; cloud-runner
  egress blocked (#2652, #2966). Owner: pm-devops.
- **Track 2 burn-down pace** — medium; 3/201 done with ~73 days to
  2027-02-19 (current rate implies well short of zero). Owner:
  pm-backend.
- **#2555 / #2559 stalled 132 days** — low; already in seen_signals,
  no owner has acted. Owner: pm-scrum-master.

## Role focus today

Rotation ran **pm-scrum-master + pm-integration** (next_index 7 →
pm-integration; last ran 2026-11-29). Scrum Master synthesis stays on
the cargo-deny wedge and sequencing (#4024 → #4025 → #4019/#4018 →
#4010). Pm-integration surfaced four new voice-OAuth integration risks
and two new action-list items (utoipa response update + reality→PM-API
timeout audit). Next rotation: **pm-tech-lead** (index 0).

## Per-role summary (this run)

- **pm-scrum-master** — top blocker is cargo-deny (#4026); 5 next-actions, 4 blockers, 4 decisions needed; dispatcher starved.
- **pm-integration** — focus on voice OAuth and RLS release discipline; #4010 is the shepherdable security gate; 4 new risks, 2 new action-list items, 3 decisions needed.

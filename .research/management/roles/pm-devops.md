# pm-devops — 2026-12-14

## Summary

Dev CI is fully green on all required workflows (Backend dev-push gate, Frontend, Frontend E2E, Quarantine-age gate, Version Drift, Docker Build Frontend/Multiplatform all green on sha 33aae39). Two meaningful gaps: (a) quarantine registry drift — actual registry.toml carries 159 rows (pm-backend 157, pm-security 2, pm-devops 0) vs sprint-status' 198 (pm-backend 190, pm-devops 6, pm-security 2); pm-devops' 6 rows are already gone but the counter still reads 6. (b) two dependabot PRs #4116 (cargo-minor-patch × 7) and #4110 (npm-minor-patch × 11) sitting at mergeable_state=unknown since 2026-12-13 — need a dispatcher pass.

## Next actions

1. **[high]** Reconcile quarantine registry drift — run `python3 .github/workflows/scripts/check-quarantine-age.py --summary` and update current_sprint.release-248-quarantine-burndown.items_completed from 3 to 201-159=42, plus per-owner bump (pm-devops 6→0, pm-security 2→2, pm-backend 190→157) — dep: *none* — DoD: sprint-status.yaml + cadence.md example numbers match registry.toml; burndown-series.jsonl has a 2026-12-14 row per owner; next phase-1.6 digest shows true 159/201
2. **[high]** Dispatch the dependabot pair #4116 (cargo-minor-patch) + #4110 (npm-minor-patch) — verify required CI contexts are green, then let auto-approve-pr.yml merge them — dep: *none* — DoD: Both PRs merged to dev or demoted to needs-human-review with a concrete blocker
3. **[medium]** Cron the quarantine-cadence summary (`check-quarantine-age.py --summary`) weekly on Monday 02:00 UTC, posting the grep-friendly token line into the daily brief so drift can't accumulate silently — dep: *none* — DoD: New `.github/workflows/quarantine-cadence.yml` (or extension of research-land.yml) landed; one green run of the cron observed
4. **[medium]** Open a fresh cloud-runner KMP egress tracking issue per the track3-mobile-native-rescope-out.md re-entry trigger (old #2652 is closed — do not reopen) and attach pm-devops + a 2027-Q1 date — dep: *none* — DoD: New issue opened with owner=pm-devops + date; sprint-status.yaml re-entry trigger line cites the new issue number
5. **[low]** Monitor research-land.yml for silent-drop — carry the 7-consecutive-day no-missed-day gate; rotate alert to Telegram digest if a day is skipped — dep: *none* — DoD: No missed routine-commit day on dev for 7 consecutive runs
6. **[low]** Review the churn signal on backend/servers/reality-server/src/routes/sso/tests.rs (2 merges this cycle, #4103 + #4104) — confirm the sso/tests.rs dedup pattern is complete or add a follow-up refactor note — dep: *pm-backend* — DoD: Either a follow-up Tier-1d signal is logged for the next sso test dedup bite, or a one-line 'sso-tests dedup complete' note is appended to sprint-status Track-1

## Risks

| Risk | P | I | Mitigation |
|---|---|---|---|
| Quarantine cadence number (198) drifted from registry reality (159) — gate still green, but burn-down trajectory looks ~22 rows worse than reality and drives false-urgency surges | high | medium | Daily reconciliation cron (action 3) + today's one-shot resync (action 1) |
| Dependabot auto-merge pipeline loop — 3 stalled re-lands in one cycle (#4113/#4114/#4109) suggests the 2-min auto-approve window is still catching some PRs with transient CI flakes | medium | low | Tune auto-approve-pr.yml retry-on-CI-finished to re-check mergeable_state=unknown after 10 min |
| Track-3 re-entry debt — no fresh KMP-egress issue exists; old #2652 closed, no owner/date on the actual unblock | medium | medium | Open a new infra issue today (action 4) with pm-devops owner + 2027-Q1 date |
| No `mobile-native.yml` or `release.yml` run in the recent push-event window — can't confirm those gates still function without a trigger commit | low | low | Next mobile-native/release-affecting PR will re-exercise them; no synthetic run needed |

## Open questions

- Is `check-quarantine-age.py --summary` writable in CI (burndown-series.jsonl is append-only) or does it need a workflow_permissions bump?
- Does auto-approve-pr.yml already retry on mergeable_state=unknown, or is that the gap behind the 3 re-lands this cycle?

## Decisions needed

- Approve a weekly quarantine-cadence cron workflow — owner: pm-devops
- Approve opening a fresh cloud-runner KMP egress tracking issue (replacing the closed #2652) with owner=pm-devops + 2027-Q1 date — owner: pm-scrum-master

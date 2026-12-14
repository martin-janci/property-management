# Risks register — PPT delivery

<sub>Generated: 2026-12-14T04:05:00Z. Source: `risks.json`.</sub>

**Summary:** 156 open risks across 10 owner roles.

## New this run

- **[medium/medium]** SSO decomposition stalls at 'tests + error-mapping carved' — sso.rs module split is now 2 bites deep without a commit to the generation-vs-authentication seam — owner: pm-scrum-master — mitigation: Pre-plan the next seam target in sprint-status Track-1 note before next cycle (SSO callback persistence most likely)
- **[high/medium]** Quarantine registry drift (cadence says 198, registry.toml is 159) risks pm-devops over-reporting burn-down and masking the pm-backend long pole (157 rows) — owner: pm-scrum-master — mitigation: Reconcile sprint-status + cadence.md with actual registry today; schedule a weekly `check-quarantine-age.py --summary` dispatch as a dispatcher cron
- **[medium/low]** Dependabot re-land cycle is swallowing dispatcher capacity — 3 stalled-review re-lands this cycle alone — owner: pm-scrum-master — mitigation: Tighten auto-approve-pr.yml to merge trusted-author dep groups once CI is green (if not already)
- **[high/medium]** Quarantine cadence number (198) drifted from registry reality (159) — gate still green, but burn-down trajectory looks ~22 rows worse than reality and drives false-urgency surges — owner: pm-devops — mitigation: Daily reconciliation cron (action 3) + today's one-shot resync (action 1)
- **[medium/low]** Dependabot auto-merge pipeline loop — 3 stalled re-lands in one cycle (#4113/#4114/#4109) suggests the 2-min auto-approve window is still catching some PRs with transient CI flakes — owner: pm-devops — mitigation: Tune auto-approve-pr.yml retry-on-CI-finished to re-check mergeable_state=unknown after 10 min
- **[medium/medium]** Track-3 re-entry debt — no fresh KMP-egress issue exists; old #2652 closed, no owner/date on the actual unblock — owner: pm-devops — mitigation: Open a new infra issue today (action 4) with pm-devops owner + 2027-Q1 date
- **[low/low]** No `mobile-native.yml` or `release.yml` run in the recent push-event window — can't confirm those gates still function without a trigger commit — owner: pm-devops — mitigation: Next mobile-native/release-affecting PR will re-exercise them; no synthetic run needed

## Full register (abridged — most-recent 30)

| id | owner | P | I | risk |
|---|---|---|---|---|
| `pm-integration-voice-oauth-contract-drift-utoipa-2026-12-08` | pm-integration | high | medium | utoipa annotations for /webhooks/voice/oauth/exchange and /refresh omit 503 (OAUTH_NOT_CONFIGURED… |
| `pm-integration-voice-oauth-refresh-rotation-loss-2026-12-08` | pm-integration | low | medium | voice_webhooks/oauth.rs refresh path — if provider rotates the refresh token and the subsequent u… |
| `pm-integration-voice-oauth-ratelimit-per-process-2026-12-08` | pm-integration | medium | low | voice-OAuth rate limiter is InProcessRateLimiter (10 per 15 min per user) — with multiple api-ser… |
| `pm-scrum-master-several-overlapping-ci-fix-prs-4027-4028-4030-could-merge-in-sequence-an-2026-12-09` | pm-scrum-master | high | medium | Several overlapping CI-fix PRs (#4027, #4028, #4030) could merge in sequence and double-apply the… |
| `pm-scrum-master-the-merge-pipeline-stays-blocked-because-cargo-deny-is-red-on-every-back-2026-12-09` | pm-scrum-master | high | high | The merge pipeline stays blocked because cargo-deny is red on every backend PR, so no feature PRs… |
| `pm-scrum-master-4029-bundles-rounds-18-37-into-one-large-pr-which-makes-review-hard-and--2026-12-09` | pm-scrum-master | medium | high | #4029 bundles rounds 18-37 into one large PR, which makes review hard and the blast radius large |
| `pm-scrum-master-the-198-row-quarantine-registry-reaches-its-2027-02-19-deadline-and-quar-2026-12-09` | pm-scrum-master | medium | high | The 198-row quarantine registry reaches its 2027-02-19 deadline and quarantine-age-gate then fail… |
| `pm-scrum-master-mobile-native-kmp-work-stays-blocked-on-the-cloud-runner-egress-issues-2-2026-12-09` | pm-scrum-master | high | low | Mobile-native (KMP) work stays blocked on the cloud-runner egress issues (#2652, #2966) |
| `pm-tech-lead-the-base-is-red-on-two-independent-failures-cargo-deny-advisories-and-th-2026-12-09` | pm-tech-lead | high | high | The base is red on two independent failures (cargo-deny advisories and the 00252 migration collis… |
| `pm-tech-lead-duplicate-fix-prs-4027-4028-4030-cause-churn-and-possible-cargo-lock-con-2026-12-09` | pm-tech-lead | medium | medium | Duplicate fix PRs (#4027/#4028/#4030) cause churn and possible Cargo.lock conflicts. If no patche… |
| `pm-tech-lead-the-quarantine-burn-down-198-of-201-rows-hard-deadline-2027-02-19-enforc-2026-12-09` | pm-tech-lead | medium | high | The quarantine burn-down (198 of 201 rows, hard deadline 2027-02-19 enforced by quarantine-age-ga… |
| `pm-tech-lead-high-churn-hotspots-common-tasks-rs-at-366-changes-financial-rs-repo-at--2026-12-09` | pm-tech-lead | medium | medium | High-churn hotspots (common/tasks.rs at 366 changes, financial.rs repo at 243, automation.rs at 2… |
| `pm-tech-lead-mobile-native-kmp-work-has-been-blocked-indefinitely-the-createlistingsc-2026-12-09` | pm-tech-lead | medium | medium | Mobile-native (KMP) work has been blocked indefinitely. The CreateListingScreen stub, the Inquiri… |
| `pm-backend-mobile-rn-followups-mistagged-pm-backend-2026-12-10` | pm-backend | high | medium | Auto-ingested post-merge follow-up issues gh-issue-4032 (NFC validFrom lower bound) and gh-issue-… |
| `pm-backend-racing-fix-prs-queue-grew-to-eight-2026-12-10` | pm-devops | high | high | Open-PR queue now holds seven overlapping cargo-deny + migration-00252 fix PRs (#4006/#4018/#4024… |
| `pm-scrum-master-dependabot-backlog-masking-drift-2026-12-11` | pm-scrum-master | medium | medium | Dependabot PR backlog piling up (7 closed-unmerged by supersession this run) masks real lockfile … |
| `pm-scrum-master-cargo-deny-opener-draft-rot-2026-12-11` | pm-scrum-master | high | medium | #4035 (nightly cargo-deny issue-opener) sat as draft for a week while the problem it would have c… |
| `pm-frontend-mobile-rn-navbutton-recurring-churn-2026-12-11` | pm-frontend | medium | low | Mobile RN NavButton/AuthContext churn still at runs_seen=2 after #3980 decomposition — suggests a… |
| `pm-frontend-kmp-code-rot-vs-rust-api-2026-12-11` | pm-frontend | medium | medium | mobile-native-kmp backlog (4 items) is cold storage until pm-devops unblocks cloud builds — KMP c… |
| `pm-qa-p1-regression-tests-missing-for-3985-security-fixes` | pm-qa | medium | high | 35/52 of PR #3985's fixes (insurance authz, member-grant revocation, meter submission authz, all … |
| `pm-qa-quarantine-cadence-mathematically-insufficient` | pm-qa | high | medium | The 17 rows/wk nominal cadence against 198 live quarantine rows across 10 Friday-ending weeks (17… |
| `pm-qa-dev-base-ci-red-at-merge-time` | pm-qa | high | high | PRs merged this cycle (PR #4063 explicitly flags this) carry a red dev base from the 00252 duplic… |
| `pm-qa-scanconsumer-false-success-generalises-to-new-payloads` | pm-qa | medium | medium | Before PR #4062, scanConsumer.ts gave a success buzz + history write for QR payloads whose option… |
| `pm-scrum-master-sso-decomposition-stalls-at-tests-error-mapping-carved-sso-rs-module-s` | pm-scrum-master | medium | medium | SSO decomposition stalls at 'tests + error-mapping carved' — sso.rs module split is now 2 bites d… |
| `pm-scrum-master-quarantine-registry-drift-cadence-says-198-registry-toml-is-159-risks` | pm-scrum-master | high | medium | Quarantine registry drift (cadence says 198, registry.toml is 159) risks pm-devops over-reporting… |
| `pm-scrum-master-dependabot-re-land-cycle-is-swallowing-dispatcher-capacity-3-stalled-r` | pm-scrum-master | medium | low | Dependabot re-land cycle is swallowing dispatcher capacity — 3 stalled-review re-lands this cycle… |
| `pm-devops-quarantine-cadence-number-198-drifted-from-registry-reality-159-gate-s` | pm-devops | high | medium | Quarantine cadence number (198) drifted from registry reality (159) — gate still green, but burn-… |
| `pm-devops-dependabot-auto-merge-pipeline-loop-3-stalled-re-lands-in-one-cycle-41` | pm-devops | medium | low | Dependabot auto-merge pipeline loop — 3 stalled re-lands in one cycle (#4113/#4114/#4109) suggest… |
| `pm-devops-track-3-re-entry-debt-no-fresh-kmp-egress-issue-exists-old-2652-closed` | pm-devops | medium | medium | Track-3 re-entry debt — no fresh KMP-egress issue exists; old #2652 closed, no owner/date on the … |
| `pm-devops-no-mobile-native-yml-or-release-yml-run-in-the-recent-push-event-windo` | pm-devops | low | low | No `mobile-native.yml` or `release.yml` run in the recent push-event window — can't confirm those… |

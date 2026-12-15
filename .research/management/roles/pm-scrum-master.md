# pm-scrum-master — 2026-12-15

> Rotating-run co-synthesis (always-on). Last run 2026-12-15 supersedes 2026-12-14.

## Summary

Steady 14-PR hardening cycle — quarantine drift reconciled end-to-end (#4119 counter sync, #4120 weekly cron, #4123 cadence-doc align), a second SSO decomposition seam landed (#4124 pending-session store → sso/sessions.rs, counter still 2/6 pending a mod.rs split), and worker-supervision extended to syndication drain (#4129). Track-3 bookkeeping closed (#4132 dispute-draft namespace per-user; the two mobile-native disposition rows now cleanly closable).

## Shipped since last run (14 PRs)

- **#4119** reconcile quarantine counter to live registry
- **#4120** weekly quarantine cadence cron
- **#4121** rotate research-land silent-drop alert to Telegram digest
- **#4122** dedup SSO no-leak body assertion
- **#4123** reconcile quarantine cadence doc with registry
- **#4124** extract pending SSO session store bounds into `sso/sessions.rs` (2nd seam carve, mod.rs still at 366 LoC)
- **#4125** sanitize SSO mobile/exchange/sync PM-call errors
- **#4126** record 2026-12-14 open-PR aging snapshot
- **#4127** sanitize `record_trend` FK error (unknown metric_name → typed 400) · **closes issue #4075**
- **#4128** push-subtree CODEOWNERS entry retry2
- **#4129** supervise syndication drain worker (worker-supervision pattern extended)
- **#4130** de-quarantine announcement tests into CI pg lane
- **#4131** record sso/tests.rs test-dedup seam in Track-1 notes
- **#4132** namespace dispute draft per user (crossuser-leak regression test, 113 LoC)

## Sprint progress

- **Active sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down (Track 3 rescoped-out 2026-12-12).
- **Modules-under-watch:** 2/6 (sso.rs has now TWO seam carves — roles.rs #4053 + sessions.rs #4124 — counter stays 2/6 until mod.rs itself drops below 250 LoC). Remaining: sso / financial / lease / llm_document.
- **Quarantine burn-down:** registry.toml = 159 open rows (pm-backend 157 / pm-security 2 / pm-devops 0). PR #4130 may reduce the pm-backend pole further once registry counter is refreshed.

## Next actions (top 6)

- **[high]** Shepherd the THIRD sso.rs seam carve (SSO callback-persistence seam, now that #4124 carved pending-session storage and #4053 carved role-mapping — mod.rs itself must be reduced before the modules-under-watch counter can flip from 2/6 to 3/6) — dep: pm-backend — DoD: A dedicated PR extracts the SSO callback persistence/state-mapping into sso/callback.rs; mod.rs drops below 250 LoC; modules-under-watch counter advances 2→3/6.
- **[high]** Verify PR #4130's de-quarantined announcement tests lower the registry row count accordingly (registry.toml should drop N announcement rows) and re-run check-quarantine-age.py --summary to confirm the pm-backend 157 pole updates — dep: pm-devops — DoD: Updated workstreams.release-248-quarantine-burndown.items_completed in sprint-status.yaml; the next weekly cadence cron run reflects the drop.
- **[medium]** Close out the 'mark the two mobile-native disposition action-list items done' row now that track-3 is formally rescoped-out (#4100 2026-12-12) AND the follow-up pm-devops fresh-cloud-runner-KMP-egress issue is pending — dep: none — DoD: The two legacy unblock-kmp-* action-list rows flipped to done or merged into pm-devops-open-a-fresh-cloud-runner item; action-list KMP count stabilises.
- **[high]** Dispatch the 4 stalled dependabot bumps (~32d) + still-open #4116/#4110 through the 2-min auto-approve gate, same cadence as the past week's #4113/#4114/#4109 re-lands — dep: pm-devops — DoD: Dependabot queue down from 6 open → ≤2; auto-approve-pr.yml logs show each PR cleared the 2-min window.
- **[medium]** Watch migration-collision retry cluster (#4006/#4018/#4019/#4024/#4025, 7–12d, carbon-copies) — pick one canonical PR, close the other four pointing at it; schedule the CI duplicate-migration-prefix guard (pm-backend-add-ci-guard-* action-list row) ahead of them — dep: pm-backend — DoD: One canonical migration-collision PR picked (the one that also lands the ci guard); other four closed-as-duplicate with a link; buffer-health refill.
- **[medium]** Audit the fire-and-forget workers now that #4129 supervised syndication_drain: list every other spawn site, confirm each either uses the worker supervisor OR has an explicit rationale in sprint-status Track-1 notes — dep: pm-backend — DoD: A single markdown table in sprint-status.yaml notes or docs/process/triage/ lists each tokio::spawn site + its supervisor status; deltas filed as follow-up actions.

## Risks

- **[high/medium]** sso.rs mod.rs stays monolithic after two seam carves (#4053 roles + #4124 sessions) — modules-under-watch counter stuck at 2/6 risks demoralising Track-1 velocity and masks that the top-file churn is unchanged (366 LoC still landing on sso/mod.rs this cycle) — mitigation: Make the third seam (callback persistence) a dedicated PR with explicit mod.rs LoC target in the description; set a 2026-12-22 soft deadline before holiday freeze.
- **[medium/medium]** Migration-collision retry cluster (5 carbon-copy PRs 7–12d old) saturates review bandwidth and signals a pattern the dispatcher is not catching early — mitigation: Land the duplicate-migration-prefix CI guard (pm-backend-add-ci-guard-* row) ahead of any new migration PRs.
- **[medium/low]** Open-PR aging — 4 dependabot bumps stalled ~32d + 2 very old (#2555/#2559 invoice/pay-by-square 139d) create backlog gravity around the auto-approve gate — mitigation: Quick triage: close #2555/#2559 or move them to next-sprint explicitly; batch-dispatch the 4 dependabot bumps today.
- **[medium/medium]** PR #4130 moved announcement tests into a CI pg lane — if the quarantine registry counter is not synced same-day, next week's cadence cron (#4120) reports a stale row count AGAIN, re-introducing drift we just closed — mitigation: Run check-quarantine-age.py --summary right after #4130 lands; add a unit assertion that registry.toml row count matches sprint-status.yaml items_completed within ±1.

## Blockers

- **sso.rs third-seam decomposition** (pm-backend) — Two seam carves landed (#4053 roles, #4124 sessions) but mod.rs itself still 366 LoC with no planned next-seam PR; counter stays 2/6 until the mod.rs split lands
- **Migration-collision retry cluster (5 PRs: #4006/#4018/#4019/#4024/#4025)** (pm-backend) — Carbon-copy PRs 7–12 days old — one must be picked as canonical, the rest closed; the ci-guard row should land FIRST to prevent re-occurrence
- **Legacy stale PRs #2555/#2559 (invoice / pay-by-square, 139d)** (pm-scrum-master) — Open 139d with no recent review or rebase — need an explicit close or next-sprint push to free review attention

## Open questions

- Does PR #4130's announcement test re-admission actually delete the row from registry.toml, or just un-ignore the test? (determines whether workstreams.release-248-quarantine-burndown.items_completed moves)
- Who owns the third sso.rs seam PR — pm-backend direct, or dispatcher-queued via a fresh plan file?
- Is the 2-min auto-approve gate tunable to a longer window for the 4 stalled dependabot bumps, or do they need manual re-run?

## Decisions needed

- Pick canonical migration-collision PR among #4006/#4018/#4019/#4024/#4025 and close the other four — owner: pm-backend
- Formally close or move legacy #2555/#2559 (invoice/pay-by-square, 139d stale) — owner: pm-scrum-master
- Confirm quarantine registry.toml ↔ sprint-status items_completed invariant (hard ±1 CI assert) — owner: pm-devops

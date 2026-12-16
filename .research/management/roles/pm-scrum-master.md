# pm-scrum-master — 2026-12-16

> Always-on role. Prior run: 2026-12-15.

## Summary

Six pm-security/refactor PRs merged in a tight burst (#4134–#4139). The third
SSO seam (#4139 callback-persistence errors) and a colocated-tests move
(#4137) landed, and the pm-security quarantine pole was reduced by #4138
(2 MFA tests fixed+deleted, not `due`-bumped). Coverage is still 49/49
stories done. Active sprint remains the Hardening & Refactor track
(modules-under-watch 2/6, quarantine burn-down in progress). Registry
counts were not re-verified this run — the sprint-status / registry
reconcile is the top next action.

## Shipped since last run

- #4139 refactor(reality-server): extract SSO callback-persistence error mapping into sso/errors.rs (third SSO seam)
- #4138 pm-security: de-quarantine 2 MFA security-boundary tests (fix+delete), which should clear the 2 pm-security registry rows
- #4137 refactor(reality-server): colocate pending-session tests beside sso/sessions.rs
- #4136 pm-security: per-IP cap for pending SSO sessions (sso/sessions.rs DoS sweep)
- #4135 pm-security typed-400 sweep: lease_abstraction DB-error paths (financial/llm_document already compliant); #4134 pm-security: reality-server cross-user draft/inquiry read regression

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down (Track 3 rescoped out 2026-12-12)
- Epics done: 0/2

## Next actions

- **[high]** Reconcile sprint-status.yaml: flip `quarantine-burndown-pm-security` from ready-for-dev to done if registry.toml shows 0 pm-security rows after #4138, and re-count pm-backend rows (157 as of 2026-12-14) after #4130 and #4138 — dep: none — DoD: sprint-status.yaml and registry.toml row counts match and `check-quarantine-age.py` passes.
- **[high]** Decide whether #4139 closes the sso/mod.rs decomposition. Re-measure mod.rs LoC (366 before this run; threshold below 250). If still ≥ 250, name the next seam; if below, move modules-under-watch from 2/6 to 3/6 — dep: pm-backend — DoD: mod.rs LoC recorded and the modules-under-watch counter updated or the next-seam PR named.
- **[high]** Review and merge open PR #4133 (parallel expert review fixes across backend, web and mobile). It is broad in scope, so split it or check it against the new sso/ and lease_abstraction changes before merge — dep: pm-tech-lead — DoD: #4133 merged or split, CI green.
- **[medium]** Start the next watch-module seam on lease (lease_abstraction.rs 253-line churn, now a hotspot) and on financial/llm_document, which pm-security found already compliant on typed-400. Pick one as the next decomposition target — dep: pm-backend — DoD: One watch-module seam PR opened with no behaviour change and `just verify` green.
- **[medium]** Carry over from 2026-12-15: dispatch the stalled dependabot bumps and #4116/#4110 through the auto-approve gate, and pick one canonical PR from the migration-collision cluster (#4006/#4018/#4019/#4024/#4025), closing the other four — dep: none — DoD: Stalled bumps merged or closed, and the collision cluster reduced to one PR.

## Risks

- **[medium/medium]** Churn on sso/tests.rs (525 LoC across three PRs, runs_seen now 4) and sso/sessions.rs (475 LoC across two PRs, now crossing the repeated-churn threshold). Rapid sequential edits to the same files may mean the seam boundaries are unstable — mitigation: Freeze further sso/sessions.rs edits until the mod.rs LoC target decision is made; batch the remaining SSO work into one PR.
- **[medium/medium]** #4133 is a broad parallel-expert-review fix PR that can conflict with the reality-server sso/ and api-server lease_abstraction changes merged today — mitigation: Rebase on dev and rerun CI, or split by backend / web / mobile.
- **[medium/low]** sprint-status.yaml may drift from registry.toml again, since quarantine counters have needed manual reconciles twice in recent runs — mitigation: Reconcile after #4138 and rely on the weekly cadence cron (#4120).
- **[low/medium]** lease_abstraction.rs is a new churn hotspot (253 LoC in one PR) inside the lease watch area, with the domain-seam split still owed — mitigation: Fold it into the next watch-module seam decision.

## Open questions

- What is the current LoC of sso/mod.rs after #4139, and is it below the 250 threshold?
- Does registry.toml now show 0 pm-security rows, and what is the exact pm-backend count after #4130 and #4138?
- Is #4133 mergeable and CI-green, and which areas does it touch?
- Did the stalled dependabot bumps and the migration-collision cluster move since 2026-12-15?
- Has pm-devops opened the fresh infra issue for the KMP egress unblock, with an owner and date?

## Decisions needed

- Declare the SSO decomposition done at three seams or require a further mod.rs split — owner: pm-backend
- Merge #4133 as one PR or split it by area — owner: pm-tech-lead
- Close or push legacy PRs #2555/#2559 — owner: pm-scrum-master

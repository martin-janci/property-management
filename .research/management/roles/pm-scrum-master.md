# pm-scrum-master — delivery synthesis

_Last ran: 2026-12-08_

## Summary
No code shipped since the last run (0 merged PRs, 7 .research chore commits only). The merge pipeline is wedged by the cargo-deny red gate (#4026), which also blocks the fix PRs #4024 and #4025, so the dispatcher claimed 0 tasks. I did not re-read sprint-status.yaml or coverage.json in detail, so the ranking below uses the Phase-1 counters and the Hardening sprint tracks.

## Sprint progress
- Sprint: Hardening & Refactor - Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Workstreams rollup: 0/3
  - **track1_modules_under_watch**: 2/6 done (vote, reports); remaining sso, financial, lease, llm_document
  - **track2_release_248_quarantine**: 3/201 done; 198 remaining (pm-backend 190, pm-devops 6, pm-security 2); deadline 2027-02-19
  - **track3_mobile_native_kmp**: 0/4 done; all blocked on cloud-runner KMP egress (#2652, #2966)

## Shipped since last run
- (nothing merged this window)

## Next actions
- [high] Unblock the cargo-deny gate (#4026). Land #4025 (migration 252 rename, pin-project-lite bump) with the serde_json advisory fix. If the gate still blocks it, add a time-boxed, documented deny.toml ignore or an admin-merge for #4024/#4025. Then close #3996's duplicate-migration-00252 item. _(owner: pm-devops; dep: none (pm-security to approve any advisory ignore))_
- [high] Review and merge the stacked CI-fix PRs in order: #4024, then #4025, then #4019, #4018 and #4010 (voice-webhook RLS release). Rebase each after the cargo-deny fix. _(owner: pm-tech-lead; dep: pm-devops (cargo-deny fix))_
- [medium] Triage the open pm-* delivery PRs (#4016, #4015, #4013) and the quarantined #3987 (sprint-status counters). Merge or close each so sprint-status.yaml reflects reality. _(owner: pm-scrum-master; dep: cargo-deny fix)_
- [medium] Restart the implementer rotation on Track 1, starting with the next oversized module (sso, then financial, lease, llm_document). In parallel, start the 2 pm-security items from the release-248 quarantine, which are the highest risk. _(owner: pm-backend; dep: dev CI green)_
- [medium] Escalate the KMP cloud-runner egress blocker (#2652, #2966): decide between allow-listing the Gradle/Maven hosts and moving the 4 mobile-native stories to a local-only mode. _(owner: pm-devops; dep: none)_

## Blockers
- **critical** — Dev CI / cargo-deny red (#4026): serde_json advisories and yanked pin-project-lite 0.2.17 · owner: pm-devops · The gate blocks every backend PR, including the fixes #4024 and #4025. The dispatcher is starved.
- **high** — Track 3 mobile-native KMP (4 stories) · owner: pm-devops · Cloud-runner KMP egress is blocked (#2652, #2966).
- **medium** — Track 2 release-248 quarantine pace · owner: pm-backend · 3 of 201 done with about 10 weeks to 2027-02-19. At this rate the deadline is at risk, and the CI wedge makes it worse.
- **low** — #2555 and #2559 (stalled 132 days) · owner: pm-scrum-master · Already in seen_signals; no owner has acted.

## Decisions needed
- Allow a time-boxed cargo-deny ignore or admin-merge to break the CI deadlock, or wait for a clean dependency bump (owner: pm-security / pm-devops)
- Re-baseline the release-248 quarantine burn-down (198 remaining, 2027-02-19 deadline) or add implementer capacity beyond pm-backend (owner: pm-tech-lead)
- Mobile-native KMP: fund the egress allow-list or defer Track 3 out of this sprint (owner: pm-devops)
- Close or merge the stalled PRs #2555 and #2559 (owner: pm-scrum-master)

## Role focus
Scrum master: stay on the cargo-deny wedge. Sequence #4025 and #4024 first, then drain the queue in order, then reset the dispatcher so it claims Track 1 and security quarantine work. Re-run the sprint-status counters after the merges. A coverage scan and a re-rank against coverage.json are needed once CI is green.

## Open questions
- Does #4025 already carry the serde_json advisory fix, or only the pin-project-lite bump and the migration rename?
- Is #3987 (sprint-status counters) quarantined because of the CI wedge or for a content reason?
- What is the current dispatcher rotation order across the 6 active rows?

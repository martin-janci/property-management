# pm-scrum-master — 2026-12-02

## Summary

The Hardening & Refactor sprint (started 2026-11-21) is still blocked on the mobile-native track. #3988 (vote.rs split) is the first real watch-module decomposition since the 2026-12-01 project-state, which had modules at 1/6. The other merges are hardening or test-only changes. 8 open PRs await review or merge, and 5 dependabot bumps have stalled.

## Shipped since last run

- #3982 anglicize residual Slovak JSDoc example in documents UI (ppt-web)
- #3983 Czech translation of registry rules save toasts, with regression guard (ppt-web i18n)
- #3984 scheduler Skip missed-tick regression test (api-server)
- #3986 sprint-status note: #3980 mobile App.tsx refactor is outside the 6 watch modules
- #3988 split `vote.rs` repository into submodules (backend/crates/db) — first completed watch-module decomposition this sprint; counter update pending
- #3989 lock in voice_webhooks post-split test detection (CI script)

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down, Mobile-native Backlog
- Workstreams: modules-under-watch in-progress (1/6 before #3988); quarantine burn-down in-progress (3/201, registry 198 rows, due 2027-02-19); mobile-native blocked (0/4)
- Epics: 1/3 done

## Blockers

- mobile-native backlog (4 items) and pm-devops-unblock-mobile-native-cloud-builds — owner: pm-devops — Cloud-runner KMP builds unavailable (#2652, #2966); claimable ≈9/72.
- PR #3985 (30 expert reviews, 54 security/correctness fixes + simplify) — owner: pm-security — Batch too large for one review pass; risks conflict with #3988 and others; needs splitting or dedicated security review.
- Stalled dependabot PRs #3446, #3447 (vitest 4→5 major), #3448, #3449, #3634 — owner: pm-tech-lead — Idle 12-19 days with no triage. #3446/#3448/#3449 are expo 57→58 (batch with SDK). #3447 major version bump.
- Stalled security PRs #3288 (vote ballot ownership), #3276 (manager actions visible to residents) — owner: pm-security — Carried from 2026-12-01 with no movement. #3444 superseded by rebased #3990 (still open).

## Next actions

- [high] Review & merge #3990, #3995, #3994; close stale #3444 — owner: pm-security
- [high] Split or review #3985 in chunks; resolve #3288 and #3276 in the same pass — owner: pm-security
- [high] Continue watch-module decomposition (sso / financial / lease / llm_document, one per PR); include workflow_executor.rs churn triage — owner: pm-backend
- [medium] Merge #3991 (reality-portal inquiry IDOR → gated Po); continue quarantine burn-down from the 2 ready-for-dev pm-security rows — owner: pm-backend
- [medium] Reconcile sprint-status: record #3988 against modules-under-watch; merge doc PRs #3987 / #3992 / #3993; decide batch/close for Expo 58 + vitest 5 — owner: pm-tech-lead

## Risks

- #3985 batch may regress or conflict with the vote.rs split and other fixes (medium / high) — mitigation: rebase onto dev after #3988, review in chunks, CI green per layer.
- Sprint counters drift because hardening PRs land without moving them (high / low) — mitigation: run map-hardening-prs-to-counters each cycle and record #3988 now.
- Quarantine registry (198 rows) will not burn down by 2027-02-19 at 3 rows / 11 days (high / medium) — mitigation: convert Postgres-required rows to a gated integration lane in bulk.
- Expo 57→58 bumps + vitest 5 major age further and conflict with lockfile (medium / medium) — mitigation: take 3 Expo bumps as one batch with SDK upgrade; verify vitest 5 in a separate PR.
- Mobile-native track stays structurally unclaimable while #2652/#2966 are unresolved (high / medium) — mitigation: escalate to pm-devops.

## Open questions

- Does #3988 vote.rs split move modules-under-watch from 1/6 to 2/6? Verify module list in workstream notes before updating counter.
- Are #3288 and #3276 still open and unreviewed? 2026-12-02 PR data does not mention them.
- Are #3987 / #3992 / #3993 doc-only and safe to merge as a batch?
- Does #3962 (mobile 2FA/password + announcement targets + financial) still need review? Dominates 14-day feature churn.
- Is there an owner or decision on the Expo SDK 58 upgrade that gates #3446 / #3448 / #3449?

## Decisions needed

- Accept, split, or reject the large batch #3985 — owner: pm-security
- Adopt policy of batching Expo 58 bumps with SDK upgrade, or close them and let dependabot reopen — owner: pm-tech-lead
- Decide whether the cloud runner gets KMP build capability, or mobile-native items move to a non-cloud track — owner: pm-devops

# Action List — PPT Research Routine

Generated: 2026-12-06T12:00:00Z


| id | owner | priority | status | action |
|---|---|---|---|---|
| pm-devops-mobile-native-disposition-decide-2026-12-05 | pm-devops | high | open | Resolve mobile-native disposition drift: #2652 + #2966 are CLOSED on GitHub but sprint-status Track 3 still reads `blocked 0/4`. Either claim one KMP backlog item (CreateListingScreen / InquiriesRe... |
| pm-devops-unblock-mobile-native-cloud-builds | pm-devops | high | open | Unblock mobile-native/KMP builds in the cloud runner (issue #2652) — still 5+ open backlog items structurally unclaimable in cloud; now compounded by #2966 so claimable=9/72 (buffer-low) |
| pm-frontend-triage-vitest-5-major-bump-2026-12-02 | pm-frontend | high | open | Triage dependabot #3447 vitest 4→5 against the ^4.1.11 pins in ppt-web / admin-web / reality-web / accounting-web: run on CI, verify vitest.config + coverage + jsdom/RTL peer compat, then merge or ... |
| pm-qa-worker-supervision-contract-test-2026-12-04 | pm-qa | high | open | Author a worker-supervision contract test template for background tasks (panic surfaces as log + metric + optional restart) and require it for every new worker route — opened against the #3794 repo... |
| pm-scrum-master-cloud-runner-kmp-swagger-ui-egress-unblock-2026-11-16 | pm-scrum-master | high | open | Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share of the backlog, and backend security PRs cannot compile. |
| pm-scrum-master-merge-4006-dup-migration-00252-2026-12-04 | pm-scrum-master | high | open | Merge PR #4006 to clear the build-breaking duplicate migration version 00252 (#3996) and the yanked pin-project-lite pin |
| pm-scrum-master-merge-4006-dup-migration-2026-12-06 | pm-scrum-master | high | open | Merge PR #4006 (fix(db): resolve duplicate migration version 00252 + bump yanked pin-project-lite). Backend.yml is red on `dev` for every backend PR until this lands. Age 3d. |
| pm-scrum-master-next-watch-module-decompose-2026-12-02 | pm-backend | high | open | Continue watch-module decomposition — sso / financial / lease / llm_document, one module per PR; include workflow_executor.rs churn triage |
| pm-scrum-master-supervise-report-automation-workers-3794-2026-12-04 | pm-scrum-master | high | open | Address #3996 follow-up: supervise the fire-and-forget report/automation workers from #3794 (join-set wrapper, panic logging, restart policy) |
| pm-scrum-master-unblock-kmp-and-swagger-ui-egress-2652-2966-2026-11-24 | pm-devops | high | open | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurally unclaimable. |
| pm-scrum-master-unblock-kmp-and-swagger-ui-egress-in-the-cloud-runner-2652-2-2026-11-20 | pm-scrum-master | high | open | Unblock KMP and swagger-ui egress in the cloud runner (#2652, #2966) |
| pm-scrum-master-unblock-kmp-swagger-ui-egress-2652-2966-2026-11-21 | pm-scrum-master | high | open | Unblock KMP + swagger-ui egress in the cloud runner (#2652, #2966) — claimable still ≈9/72 |
| pm-scrum-master-unblock-mobile-native-kmp-swagger-ui-egress-in-the-cloud-run-2026-11-22 | pm-scrum-master | high | open | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurally unclaimable |
| pm-security-audit-3794-worker-tenant-context-2026-12-06 | pm-security | high | open | Audit the fire-and-forget tokio::spawn report/automation workers from PR #3794 (tracked by #3996) for tenant-context propagation. Confirm every spawned future opens its own RLS-scoped connection (s... |
| pm-security-shepherd-4010-voice-webhook-rls-release-2026-12-06 | pm-security | high | open | Shepherd PR #4010 (api-handlers voice-webhook RLS no release on error) through merge — security gate: RLS connection must be released on panic AND Err paths so tenant context does not leak to the n... |
| pm-tech-lead-watch-module-graduation-rule-2026-11-30 | pm-tech-lead | high | open | Define watch-module graduation rule (<800 LoC AND characterization tests AND runs_seen resets to 0 for 14d) — ratify or counter never ticks |
| pm-backend-add-a-regression-test-for-3975-covering-the-scheduler-s-skip | pm-backend | high | in-progress | Add a regression test for #3975, covering the scheduler's Skip missed-tick behavior in build_ticker (backend/servers/api-server/src/services/scheduler/mod.rs, around lines 284-287). A tokio paused-... |
| pm-data-hardening-burndown-series-2026-11-28 | pm-devops | high | in-progress | Add a machine-readable Hardening burn-down series (date, workstream, rows_total, rows_deleted, rows_converted_to_gated_lane, due_bumps) generated from .github/quarantine/registry.toml and appended ... |
| pm-data-notification-group-retention-2026-11-28 | pm-backend | high | in-progress | Define grouped-notification retention/reset semantics for nil-id event-type groups (#3863 aftermath); record pre/post-#3863 cutoff for notification-group metrics |
| pm-frontend-promote-drafts-3714-ppt-web-date-number-locale-formatters-an-2026-11-22-retry1 | pm-frontend | high | in-progress | Promote drafts #3714 (ppt-web date/number locale formatters) and #3715 (ppt-web native confirm dialogs) to ready-for-review within 48h — both are from the 2026-11-19/20 action-list and are the only... |
| pm-scrum-master-3612-supersede-check-2026-11-19-retry1 | pm-scrum-master | high | in-progress | Decide fate of #3612 (paginate agency import history): #3610 fixed total; confirm if #3612 still adds page/offset or close as superseded [retry 1/2 of failed pm-scrum-master-3612-supersede-check-20... |
| pm-scrum-master-listings-rs-merge-sequence-2026-11-19-retry1 | pm-scrum-master | high | in-progress | Sequence listings.rs PRs: rebase #3617 (record_view existence + per-IP throttle) and #3628 (suggestions region seed); merge #3617 first (security-flavored) [retry 1/2 of failed pm-scrum-master-list... |
| pm-scrum-master-map-hardening-prs-to-counters-2026-11-28 | pm-tech-lead | high | in-progress | Map merged hardening PRs to modules-under-watch and quarantine-burndown counters and update sprint-status.yaml |
| pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2026-11-21-retry1 | pm-scrum-master | high | in-progress | Sweep the new push/ and voice_webhooks/ child modules for the RLS-before-verify ordering bug that survived the split [retry 1/2 of failed pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2... |
| code-review-mobile-native-kmp-create-listing-not-wired | pm-backend | medium | open | KMP realtor CreateListingScreen onSubmit is a NotImplementedError stub — form data discarded |
| code-review-mobile-native-kmp-inquiries-response-contract | pm-backend | medium | open | mobile-native-kmp InquiriesResponse required page_size mismatches reality-server `limit` — MissingFieldException on every real /inquiries + /realtors/inquiries call |
| gh-issue-4001 | pm-tech-lead | medium | open | stalled-pr: pm-backend-update-the-sprint-status-yaml-counters-and-notes-to-cover-39 (approved PR #3987 — non-mechanical conflict) (Closes #4001) |
| pm-backend-address-mobile-native-stubs-2026-11-21 | pm-backend | medium | open | Address mobile-native stubs: CreateListingScreen onSubmit NotImplementedError + InquiriesResponse page_size/limit contract mismatch + Ktor HttpTimeout default. Package as one KMP PR per issue once ... |
| pm-backend-update-the-sprint-status-yaml-counters-and-notes-to-cover-39 | pm-backend | medium | open | Update the sprint-status.yaml counters and notes to cover #3971-#3975 and #3981. Say these are hardening PRs, not decompositions, and do not change items_completed. |
| pm-devops-quarantine-burn-pm-devops-rows-2026-12-05 | pm-devops | medium | open | Burn down the 6 pm-devops-owned rows in .github/quarantine/registry.toml (74 days to 2027-02-19 shared deadline). Convert the flaky/infra-gated tests to a gated integration-test lane and delete the... |
| pm-qa-3985-fix-to-test-map-2026-12-04 | pm-qa | medium | open | Produce a fix-to-test map for PR #3985 (54 fixes / 19 new tests across 100 files): list each fix's regression test or justify absence — ratio ≈0.35 risks silent re-regression |
| pm-qa-confirm-non-kmp-medium-confidence-2026-11-09 | pm-qa | medium | open | QA audit: non-mobile-native backlog items with confidence=medium need a one-shot verification step before Phase 3 can promote them |
| pm-qa-quarantine-weekly-slice-plan-2026-12-04 | pm-qa | medium | open | Publish a weekly quarantine burn-down slice plan (target ≈17 rows/wk) covering pm-backend 190 / pm-devops 6 / pm-security 2 rows ahead of the 2027-02-19 deadline — concrete batches + owners per week |
| pm-scrum-master-decompose-watch-sso-financial-lease-llm-2026-12-06 | pm-scrum-master | medium | open | Continue Track-1 watch-module decomposition — sso / financial / lease / llm_document, one per PR, behavior-preserving. 2/6 done (reports, vote); 4 modules remain. |
| pm-scrum-master-dedupe-action-list-kmp-variants-2026-11-30 | pm-scrum-master | medium | open | Dedupe action-list rows for KMP cloud-runner unblock — 5 pm-scrum-master-* variants saturate top-5 priority slots; collapse to canonical pm-devops row |
| pm-scrum-master-stalled-dependabot-batch-2026-12-04 | pm-scrum-master | medium | open | Batch-triage stalled dependabot PRs #3945 npm-minor (5d), #3832 cargo-minor (8d), #3830 gradle-minor (8d), #3831 sqlx (8d), #3634 kotlinx-serialization (15d), #4007 ktor (1d): decide merge/defer/cl... |
| pm-scrum-master-triage-4001-stalled-pr-3987-2026-12-04 | pm-scrum-master | medium | open | Triage issue #4001 (stalled PR #3987 sprint-status counters/notes) — either revive author, reassign, or close PR and reopen the counter task against a fresh branch |
| pm-scrum-master-unblock-kmp-cloud-builds-2652-2966-or-declare-the-mobile-nat | pm-scrum-master | medium | open | Unblock KMP cloud builds (#2652, #2966) or declare the mobile-native track out of cloud scope for this sprint |
| pm-security-quarantine-burn-rls-penetration-2026-12-06 | pm-security | medium | open | Plan the 2 pm-security-owned rows in .github/quarantine/registry.toml (RLS/penetration coverage) burn-down ahead of the 2027-02-19 shared deadline (74 days). Prefer FIX+DELETE over bumping `due`; c... |
| pm-security-submit-overwrite-semantics-2026-11-25 | pm-security | medium | open | Fix submit overwrite semantics on person_month_submissions: ON CONFLICT DO UPDATE lets a co-resident overwrite another resident's pending proposal and rewrites submitted_by. Decide: reject or audit... |
| pm-tech-lead-draft-pr-surge-audit-2026-11-30 | pm-tech-lead | medium | open | Draft-PR surge audit — 11 drafts open, 5 in last 2h; confirm these are legitimate dispatcher auto-opens, not a verdict=changes retry loop |
| code-review-ppt-web-core-logout-purge-disputes-leases-iot-retry1 | pm-security | medium | in-progress | ppt web core logout purge disputes leases iot [retry 1/2 of failed code-review-ppt-web-core-logout-purge-disputes-leases-iot] |
| code-review-ppt-web-ui-community-wired-nonfunctional-retry1 | pm-backend | medium | in-progress | ppt web ui community wired nonfunctional [retry 1/2 of failed code-review-ppt-web-ui-community-wired-nonfunctional] |
| gh-issue-3834 | pm-tech-lead | medium | in-progress | Follow-up: guest-report submission dates hardcoded to en-GB despite full i18n (PR #3816) (Closes #3834) |
| gh-issue-3941 | pm-tech-lead | medium | in-progress | stalled-pr: code-review-mobile-rn-helpcenter-content-hardcoded-english (approved PR #3916 — non-mechanical conflict) (Closes #3941) |
| pm-scrum-master-promote-or-close-the-5-draft-prs-3713-dispatcher-dev-truth-g-2026-11-22-retry1 | pm-scrum-master | medium | in-progress | Promote-or-close the 5 draft PRs (#3713 dispatcher dev-truth guard, #3714 ppt-web date/number locale, #3715 ppt-web native confirm dialogs, #3676/#3677 mobile-rn i18n) [retry 1/2 of failed pm-scrum... |
| pm-scrum-master-triage-new-issue-3711-dispatcher-signals-promote-dev-truth-g-2026-11-22-retry1 | pm-scrum-master | medium | in-progress | Triage new issue #3711 (dispatcher signals-promote dev-truth guard follow-up) into the dispatcher-reliability track [retry 1/2 of failed pm-scrum-master-triage-new-issue-3711-dispatcher-signals-pro... |
| code-review-api-handlers-voice-webhook-rls-no-release-on-error | pm-backend | low | open | api handlers voice webhook rls no release on error |
| code-review-api-handlers-webhook-ssrf-loopback-failopen-retry1 | pm-backend | low | open | api handlers webhook ssrf loopback failopen [retry 1/2 of failed code-review-api-handlers-webhook-ssrf-loopback-failopen] |
| code-review-mobile-native-kmp-http-client-no-timeout | pm-backend | low | open | Shared Ktor HttpClient has no HttpTimeout - mobile API calls can hang indefinitely |
| code-review-mobile-native-kmp-my-listings-pagination-cap | pm-backend | low | open | Reality mobile MyListings + portfolio analytics silently cap at 100 listings (no pagination) |
| code-review-mobile-native-kmp-sso-error-body-unguarded | pm-backend | low | open | KMP realtor SSO error-body parsing is unguarded — crashes on non-JSON response |
| code-review-mobile-rn-helpcenter-content-hardcoded-english | pm-backend | low | open | HelpCenter.ts FAQ content + category labels hardcoded English — sk/cs/de/pl/hu users see localized nav around an English FAQ list |
| code-review-mobile-rn-sync-components-zero-tests | pm-qa | low | open | mobile sync/* components ship with zero tests; shell tests jest.mock them to null — offline-sync UI untested |
| code-review-reality-server-dup-url-validators-retry1 | pm-tech-lead | low | open | reality server dup url validators [retry 1/2 of failed code-review-reality-server-dup-url-validators] |
| pm-qa-4010-voice-webhook-rls-release-test-2026-12-04 | pm-qa | low | open | Verify the RLS release-on-error test shipped with #4010 (api-handlers voice webhook) covers the panic path, not only Err returns — cover with a #[should_panic] variant if missing |
| pm-qa-mobile-biome-lint-gate-parity-test-2026-12-04 | pm-qa | low | open | Add a mobile-rn CI parity test that introduces a deliberate biome warn and asserts the lint gate fails after #3994 flip-back — prevents silent regress to warn-only |
| pm-scrum-master-record-vote-split-counter-ack-2026-12-04 | pm-scrum-master | low | open | Verify sprint-status modules-under-watch counter reads 2/6 post-#3997 and that watch-backend-repositories-vote is marked done in development_status |
| refactor-crates-integrations-workflow-executor-churn-2026-12-01 | pm-tech-lead | low | open | churn: backend/crates/integrations/src/workflow_executor.rs — 2 no-op-success fixes in one day (104 lines) |
| refactor-mobile-navbutton-born-artifact-2026-12-01 | pm-tech-lead | low | open | churn-watch: NavButton.tsx newly extracted from App.tsx in PR #3980 (84 lines) — monitor stability |
| risky-churn-pr-3524-pl-json-retry2 | pm-qa | low | open | PR #3524 i18n leaf-parity fix on top-churn pl.json without a parity test — follow-up #3531 re-opened the same gap [retry 2/2 of failed risky-churn-pr-3524-pl-json] |
| stalled-review-pr-3262 | pm-devops | low | open | stalled review: PR #3262 feat(ppt-web) wire budgets list/create/detail to api-server (27d idle) |
| stalled-review-pr-3272 | pm-devops | low | open | stalled review: PR #3272 feat(epic-19) lease edit/renew/terminate, i18n (26d idle) |
| stalled-review-pr-3276 | pm-security | low | open | stalled review: PR #3276 fix(ppt-web) hide manager actions from residents (26d idle) |
| stalled-review-pr-3288 | pm-security | low | open | stalled review: PR #3288 fix(api-server) vote ballots ownership, scope reply parents (26d idle) |
| stalled-review-pr-3443 | pm-tech-lead | low | open | stalled review: PR #3443 chore(deps) bump utoipa-swagger-ui 9.0.2->10.0.2 (18d idle) |
| stalled-review-pr-3446 | pm-tech-lead | low | open | stalled review: PR #3446 chore(deps) bump expo-secure-store 57.0.3->58.0.3 (19d idle) |
| stalled-review-pr-3447 | pm-tech-lead | low | open | stalled review: PR #3447 chore(deps-dev) bump vitest 4.1.11->5.1.2 (19d idle, major) |
| stalled-review-pr-3448 | pm-tech-lead | low | open | stalled review: PR #3448 chore(deps) bump expo-device 57.0.2->58.0.5 (19d idle) |
| stalled-review-pr-3449 | pm-tech-lead | low | open | stalled review: PR #3449 chore(deps) bump expo-status-bar 57.0.1->58.0.5 (19d idle) |
| stalled-review-pr-3634 | pm-tech-lead | low | open | stalled review: PR #3634 chore(deps) bump kotlinx-serialization-json 1.12.0->1.13.0 (12d idle) |
| code-review-ai-ocr-rls-bypass-pattern | pm-tech-lead | low | in-progress | ai ocr rls bypass pattern |
| code-review-api-core-authz-require-perm-fail-open | pm-backend | low | in-progress | api core authz require perm fail open |
| code-review-api-core-digest-sweep-lock-release-leak-retry1 | pm-tech-lead | low | in-progress | release_digest_sweep returns a failed-unlock connection to the pool (advisory-lock leak) [retry 1/2 of failed code-review-api-core-digest-sweep-lock-release-leak] |
| code-review-api-core-digest-worker-no-replica-claim | pm-backend | low | in-progress | api core digest worker no replica claim |
| code-review-api-core-idempotency-tx-across-handler | pm-backend | low | in-progress | [NEEDS-RESCOPE: confirmed real bug; true fix needs a db-migration slice (pending-claim ledger) + #[sqlx::test] w/ Postgres — out of rust-backend scope] api core idempotency tx across handler |
| code-review-api-handlers-install-empty-cred-default | pm-backend | low | in-progress | api handlers install empty cred default |
| code-review-api-handlers-install-webhook-example-url | pm-backend | low | in-progress | api handlers install webhook example url |
| code-review-api-handlers-summarize-discards-persist-err | pm-backend | low | in-progress | api handlers summarize discards persist err |
| code-review-api-handlers-tenant-config-rls-clear-swallowed | pm-backend | low | in-progress | api handlers tenant config rls clear swallowed |
| code-review-mobile-rn-fault-category-i18n | pm-backend | low | in-progress | mobile rn fault category i18n |
| code-review-mobile-rn-list-search-placeholders-i18n | pm-backend | low | in-progress | mobile rn list search placeholders i18n |
| code-review-mobile-rn-untested-nfc-credentials | pm-tech-lead | low | in-progress | mobile rn untested nfc credentials |
| code-review-ppt-web-core-route-auth-guard-gap | pm-security | low | in-progress | ppt web core route auth guard gap |
| code-review-ppt-web-core-websocket-prod-console | pm-backend | low | in-progress | ppt web core websocket prod console |
| code-review-ppt-web-core-ws-stale-token-on-refresh | pm-backend | low | in-progress | ppt web core ws stale token on refresh |
| code-review-ppt-web-ui-bookfacility-silent-availability | pm-backend | low | in-progress | ppt web ui bookfacility silent availability |
| code-review-ppt-web-ui-financial-feature-no-i18n | pm-backend | low | in-progress | ppt web ui financial feature no i18n |
| code-review-ppt-web-ui-templatelibrary-silent-mutation-fail | pm-backend | low | in-progress | ppt web ui templatelibrary silent mutation fail |
| code-review-reality-server-import-jobs-total-pagelen | pm-backend | low | in-progress | reality server import jobs total pagelen |
| code-review-reality-server-members-noauth | pm-security | low | in-progress | reality server members noauth |
| code-review-reality-web-layoutsections-dup-key | pm-backend | low | in-progress | reality web layoutsections dup key |
| pm-integration-notification-retention-contract-2026-11-29 | pm-integration | low | in-progress | Verify #3911 nil-id notification-group retention + cohort metric — check for wire-contract changes or backfill needs |

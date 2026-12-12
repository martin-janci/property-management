# Action list — 2026-12-12T00:00:00Z

<sub>Auto-generated from `action-list.json`. Do not edit directly — update the JSON and regenerate.</sub>

## Open (highest priority first)

| id | action | owner | priority | depends_on |
|---|---|---|---|---|
| `pm-devops-unblock-mobile-native-cloud-builds` | Unblock mobile-native/KMP builds in the cloud runner (issue #2652) — still 5+ open backlog items structurally unclaimable in cloud; now compounded by #2966 so c | pm-devops | high | — |
| `pm-scrum-master-cloud-runner-kmp-swagger-ui-egress-unblock-2026-11-16` | Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share of the backlog, and backend security PRs can | pm-scrum-master | high | — |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-in-the-cloud-runner-2652-2-2026-11-20` | Unblock KMP and swagger-ui egress in the cloud runner (#2652, #2966) | pm-scrum-master | high | — |
| `pm-scrum-master-unblock-kmp-swagger-ui-egress-2652-2966-2026-11-21` | Unblock KMP + swagger-ui egress in the cloud runner (#2652, #2966) — claimable still ≈9/72 | pm-scrum-master | high | — |
| `pm-scrum-master-unblock-mobile-native-kmp-swagger-ui-egress-in-the-cloud-run-2026-11-22` | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurally unclaimable | pm-scrum-master | high | — |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-2652-2966-2026-11-24` | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurally unclaimable. | pm-devops | high | — |
| `pm-tech-lead-watch-module-graduation-rule-2026-11-30` | Define watch-module graduation rule (<800 LoC AND characterization tests AND runs_seen resets to 0 for 14d) — ratify or counter never ticks | pm-tech-lead | high | UNRESOLVED:pm-scrum-master |
| `pm-qa-worker-supervision-contract-test-2026-12-04` | Author a worker-supervision contract test template for background tasks (panic surfaces as log + metric + optional restart) and require it for every new worker  | pm-qa | high | — |
| `pm-devops-mobile-native-disposition-decide-2026-12-05` | Resolve mobile-native disposition drift: #2652 + #2966 are CLOSED on GitHub but sprint-status Track 3 still reads `blocked 0/4`. Either claim one KMP backlog it | pm-devops | high | UNRESOLVED:pm-tech-lead |
| `pm-security-shepherd-4010-voice-webhook-rls-release-2026-12-06` | Shepherd PR #4010 (api-handlers voice-webhook RLS no release on error) through merge — security gate: RLS connection must be released on panic AND Err paths so  | pm-security | high | UNRESOLVED:pm-qa |
| `pm-security-audit-3794-worker-tenant-context-2026-12-06` | Audit the fire-and-forget tokio::spawn report/automation workers from PR #3794 (tracked by #3996) for tenant-context propagation. Confirm every spawned future o | pm-security | high | UNRESOLVED:pm-scrum-master |
| `pm-scrum-master-rebase-merge-approved-queue-post-cargo-deny-2026-12-11` | Rebase & merge the approved PR queue now that cargo-deny is green on dev (#4013 quarantine burn-down, #4016 worker-supervision contract test); #4000/#4010/#4015 | pm-scrum-master | high | UNRESOLVED:pm-backend |
| `pm-qa-backfill-p1-regression-tests-from-3985-map-2026-12-12` | Back-fill the 35 untested P1 regression tests catalogued in docs/validation/fix-to-test-map-pr-3985.md (insurance authz, member-grant revocation, meter submissi | pm-qa | high | — |
| `pm-qa-launch-w1-quarantine-burndown-batch-2026-12-12` | Launch W1 of the 2026-12-04 quarantine weekly slice plan (docs/process/triage/2026-12-04-quarantine-burndown-slice-plan.md). Target the front-loaded devops/secu | pm-qa | high | — |
| `pm-qa-dev-base-ci-smoke-after-00252-repair-2026-12-12` | Smoke dev base CI after the 00252 duplicate-migration repair runbook (PR #4052) lands: observe one green run of backend.yml + frontend.yml + mobile-native.yml o | pm-qa | high | UNRESOLVED:pm-backend 00252 migration repair runbook (#4052) merged |
| `code-review-mobile-native-kmp-create-listing-not-wired` | KMP realtor CreateListingScreen onSubmit is a NotImplementedError stub — form data discarded | pm-backend | medium | — |
| `code-review-mobile-native-kmp-inquiries-response-contract` | mobile-native-kmp InquiriesResponse required page_size mismatches reality-server `limit` — MissingFieldException on every real /inquiries + /realtors/inquiries  | pm-backend | medium | — |
| `pm-qa-confirm-non-kmp-medium-confidence-2026-11-09` | QA audit: non-mobile-native backlog items with confidence=medium need a one-shot verification step before Phase 3 can promote them | pm-qa | medium | — |
| `pm-backend-address-mobile-native-stubs-2026-11-21` | Address mobile-native stubs: CreateListingScreen onSubmit NotImplementedError + InquiriesResponse page_size/limit contract mismatch + Ktor HttpTimeout default.  | pm-backend | medium | — |
| `pm-security-submit-overwrite-semantics-2026-11-25` | Fix submit overwrite semantics on person_month_submissions: ON CONFLICT DO UPDATE lets a co-resident overwrite another resident's pending proposal and rewrites  | pm-security | medium | UNRESOLVED:pm-product decision on reject vs audit |
| `pm-tech-lead-draft-pr-surge-audit-2026-11-30` | Draft-PR surge audit — 11 drafts open, 5 in last 2h; confirm these are legitimate dispatcher auto-opens, not a verdict=changes retry loop | pm-tech-lead | medium | UNRESOLVED:dispatcher owner |
| `pm-scrum-master-dedupe-action-list-kmp-variants-2026-11-30` | Dedupe action-list rows for KMP cloud-runner unblock — 5 pm-scrum-master-* variants saturate top-5 priority slots; collapse to canonical pm-devops row | pm-scrum-master | medium | — |
| `pm-scrum-master-unblock-kmp-cloud-builds-2652-2966-or-declare-the-mobile-nat` | Unblock KMP cloud builds (#2652, #2966) or declare the mobile-native track out of cloud scope for this sprint | pm-scrum-master | medium | — |
| `pm-security-quarantine-burn-rls-penetration-2026-12-06` | Plan the 2 pm-security-owned rows in .github/quarantine/registry.toml (RLS/penetration coverage) burn-down ahead of the 2027-02-19 shared deadline (74 days). Pr | pm-security | medium | UNRESOLVED:pm-qa |
| `pm-scrum-master-decompose-watch-sso-financial-lease-llm-2026-12-06` | Continue Track-1 watch-module decomposition — sso / financial / lease / llm_document, one per PR, behavior-preserving. 2/6 done (reports, vote); 4 modules remai | pm-scrum-master | medium | UNRESOLVED:pm-backend |
| `pm-data-portfolio-trends-backfill-semantics-2026-12-07` | Review the 00252 portfolio-trends reconcile backfill (COALESCE(value, end_value, 0)). Decide whether legacy NULL end_value rows should be NULL or excluded rathe | pm-backend | medium | — |
| `pm-integration-update-utoipa-voice-oauth-responses-2026-12-08` | Update utoipa responses for /webhooks/voice/oauth/exchange and /refresh (400 OAuthError, 503), then regenerate the TypeSpec/OpenAPI and TS/Kotlin clients | pm-integration | medium | gh-issue-4026 |
| `pm-scrum-master-resume-the-release-248-quarantine-burn-down-for-the-190-pm-backend-rows--2026-12-09` | Resume the release-248 quarantine burn-down for the 190 pm-backend rows by adding a gated Postgres integration-test lane, then delete the rows it covers | pm-scrum-master | medium | — |
| `pm-scrum-master-start-the-domain-seam-split-of-the-oversized-modules-under-watch-sso-rs--2026-12-09` | Start the domain-seam split of the oversized modules under watch (sso.rs, financial.rs, lease.rs, llm_document.rs), beginning with sso.rs, which has the most se | pm-scrum-master | medium | — |
| `pm-backend-retag-4032-4033-pm-frontend-2026-12-10` | Re-tag gh-issue-4032 (NFC validFrom lower bound) and gh-issue-4033 (QR scan silent no-op) to owner_role=pm-frontend and set priority=medium. Both are React Nati | pm-scrum-master | medium | — |
| `pm-backend-track1-rescope-churn-hotspots-2026-12-10` | Re-scope Track 1 (modules-under-watch) against the current 14-day churn window. Open hotspots backend/servers/api-server/src/routes/common/tasks.rs (366), finan | pm-tech-lead | medium | — |
| `pm-backend-resume-quarantine-burndown-gated-pg-lane-2026-12-10` | Resume pm-backend release-248 quarantine burn-down: open a PR that moves the first 10-20 'requires Postgres test DB' rows out of .github/quarantine/registry.tom | pm-backend | medium | pm-backend-shepherd-4031-canonical-cargo-deny-fix-2026-12-10 |
| `pm-scrum-master-formal-track3-rescope-or-owner-date-2026-12-10` | Formally re-scope Track 3 (mobile-native, 4 blocked items) out of the current sprint OR assign a concrete pm-devops owner-and-date for the #2652/#2966 cloud-run | pm-scrum-master | medium | — |
| `pm-scrum-master-resolve-4034-stalled-pr-follow-up-2026-12-11` | Resolve stalled-pr follow-up issue #4034 (PR #3987 sprint-status counter update quarantined by SLA) — reopen with current counters or close with explicit skip r | pm-scrum-master | medium | UNRESOLVED:pm-backend |
| `gh-issue-4046` | stalled-pr: pm-qa-worker-supervision-contract-test-2026-12-04 (approved PR #4016 — non-mechanical conflict) (Closes #4046) | pm-tech-lead | medium | — |
| `pm-qa-scanconsumer-silent-no-op-contract-test-2026-12-12` | Add a contract test over scanConsumer.ts that asserts status='unhandled' + no persist + error buzz for EVERY payload-type variant when the corresponding optiona | pm-qa | medium | — |
| `code-review-mobile-native-kmp-http-client-no-timeout` | Shared Ktor HttpClient has no HttpTimeout - mobile API calls can hang indefinitely | pm-backend | low | — |
| `code-review-mobile-native-kmp-my-listings-pagination-cap` | Reality mobile MyListings + portfolio analytics silently cap at 100 listings (no pagination) | pm-backend | low | — |
| `code-review-mobile-native-kmp-sso-error-body-unguarded` | KMP realtor SSO error-body parsing is unguarded — crashes on non-JSON response | pm-backend | low | — |
| `refactor-crates-integrations-workflow-executor-churn-2026-12-01` | churn: backend/crates/integrations/src/workflow_executor.rs — 2 no-op-success fixes in one day (104 lines) | pm-tech-lead | low | — |
| `stalled-review-pr-3272` | stalled review: PR #3272 feat(epic-19) lease edit/renew/terminate, i18n (26d idle) | pm-devops | low | — |
| `stalled-review-pr-3276` | stalled review: PR #3276 fix(ppt-web) hide manager actions from residents (26d idle) | pm-security | low | — |
| `stalled-review-pr-3288` | stalled review: PR #3288 fix(api-server) vote ballots ownership, scope reply parents (26d idle) | pm-security | low | — |
| `stalled-review-pr-3443` | stalled review: PR #3443 chore(deps) bump utoipa-swagger-ui 9.0.2->10.0.2 (18d idle) | pm-tech-lead | low | — |
| `risky-churn-pr-3524-pl-json-retry2` | PR #3524 i18n leaf-parity fix on top-churn pl.json without a parity test — follow-up #3531 re-opened the same gap [retry 2/2 of failed risky-churn-pr-3524-pl-js | pm-qa | low | — |
| `stalled-review-pr-3446` | stalled review: PR #3446 chore(deps) bump expo-secure-store 57.0.3->58.0.3 (19d idle) | pm-tech-lead | low | — |
| `stalled-review-pr-3447` | stalled review: PR #3447 chore(deps-dev) bump vitest 4.1.11->5.1.2 (19d idle, major) | pm-tech-lead | low | — |
| `stalled-review-pr-3448` | stalled review: PR #3448 chore(deps) bump expo-device 57.0.2->58.0.5 (19d idle) | pm-tech-lead | low | — |
| `stalled-review-pr-3449` | stalled review: PR #3449 chore(deps) bump expo-status-bar 57.0.1->58.0.5 (19d idle) | pm-tech-lead | low | — |
| `stalled-review-pr-3634` | stalled review: PR #3634 chore(deps) bump kotlinx-serialization-json 1.12.0->1.13.0 (12d idle) | pm-tech-lead | low | — |
| `code-review-reality-server-dup-url-validators-retry1` | reality server dup url validators [retry 1/2 of failed code-review-reality-server-dup-url-validators] | pm-tech-lead | low | — |
| `pm-scrum-master-record-vote-split-counter-ack-2026-12-04` | Verify sprint-status modules-under-watch counter reads 2/6 post-#3997 and that watch-backend-repositories-vote is marked done in development_status | pm-scrum-master | low | — |
| `pm-qa-mobile-biome-lint-gate-parity-test-2026-12-04` | Add a mobile-rn CI parity test that introduces a deliberate biome warn and asserts the lint gate fails after #3994 flip-back — prevents silent regress to warn-o | pm-qa | low | — |
| `pm-qa-4010-voice-webhook-rls-release-test-2026-12-04` | Verify the RLS release-on-error test shipped with #4010 (api-handlers voice webhook) covers the panic path, not only Err returns — cover with a #[should_panic]  | pm-qa | low | — |
| `pm-scrum-master-re-check-the-kmp-cloud-runner-blockers-2652-2966-and-decide-whether-to-u-2026-12-09` | Re-check the KMP cloud-runner blockers (#2652, #2966) and decide whether to unblock the 4 mobile-native items | pm-scrum-master | low | — |
| `pm-tech-lead-re-evaluate-track-3-mobile-native-blocked-on-2652-2966-and-the-parked-nf-2026-12-09` | Re-evaluate Track 3 (mobile-native, blocked on #2652/#2966) and the parked NFR baselining. Either assign an owner and date to the egress unblock or explicitly d | pm-tech-lead | low | — |
| `pm-scrum-master-record-sso-roles-extraction-counter-ack-2026-12-12` | Update current_sprint.development_status.watch-reality-server-routes-sso note to record PR #4053 (extract SSO role-mapping into sso/roles.rs) as the FIRST domai | pm-scrum-master | low | — |
| `pm-scrum-master-shepherd-mobile-coverage-dividend-2026-12-12` | Shepherd the two just-merged mobile RN test adds (PR #4063 sync components, PR #4047 AnnouncementDetailScreen) + the vitest 5 bump (#4054) into a single sprint- | pm-scrum-master | low | — |

## In-progress

| id | owner | priority |
|---|---|---|
| `code-review-api-core-digest-worker-no-replica-claim` | pm-backend | low |
| `code-review-api-handlers-tenant-config-rls-clear-swallowed` | pm-backend | low |
| `code-review-mobile-rn-list-search-placeholders-i18n` | pm-backend | low |
| `code-review-ppt-web-ui-bookfacility-silent-availability` | pm-backend | low |
| `code-review-api-handlers-summarize-discards-persist-err` | pm-backend | low |
| `code-review-ppt-web-core-logout-purge-disputes-leases-iot-retry1` | pm-security | medium |
| `code-review-reality-web-layoutsections-dup-key` | pm-backend | low |
| `code-review-api-core-idempotency-tx-across-handler` | pm-backend | low |
| `code-review-api-core-digest-sweep-lock-release-leak-retry1` | pm-tech-lead | low |
| `code-review-mobile-rn-untested-nfc-credentials` | pm-tech-lead | low |
| `code-review-ppt-web-ui-financial-feature-no-i18n` | pm-backend | low |
| `code-review-ppt-web-ui-templatelibrary-silent-mutation-fail` | pm-backend | low |
| `code-review-api-handlers-install-empty-cred-default` | pm-backend | low |
| `gh-issue-3834` | pm-tech-lead | medium |
| `code-review-ppt-web-core-ws-stale-token-on-refresh` | pm-backend | low |
| `code-review-ai-ocr-rls-bypass-pattern` | pm-tech-lead | low |
| `code-review-reality-server-members-noauth` | pm-security | low |
| `code-review-api-core-authz-require-perm-fail-open` | pm-backend | low |
| `code-review-ppt-web-core-websocket-prod-console` | pm-backend | low |
| `code-review-mobile-rn-fault-category-i18n` | pm-backend | low |
| `code-review-api-handlers-install-webhook-example-url` | pm-backend | low |
| `code-review-ppt-web-core-route-auth-guard-gap` | pm-security | low |
| `pm-scrum-master-map-hardening-prs-to-counters-2026-11-28` | pm-tech-lead | high |
| `pm-data-notification-group-retention-2026-11-28` | pm-backend | high |
| `pm-data-hardening-burndown-series-2026-11-28` | pm-devops | high |
| `pm-scrum-master-3612-supersede-check-2026-11-19-retry1` | pm-scrum-master | high |
| `pm-scrum-master-listings-rs-merge-sequence-2026-11-19-retry1` | pm-scrum-master | high |
| `pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2026-11-21-retry1` | pm-scrum-master | high |
| `pm-integration-notification-retention-contract-2026-11-29` | pm-integration | low |
| `gh-issue-3941` | pm-tech-lead | medium |
| `code-review-ppt-web-ui-community-wired-nonfunctional-retry1` | pm-backend | medium |
| `pm-frontend-promote-drafts-3714-ppt-web-date-number-locale-formatters-an-2026-11-22-retry1` | pm-frontend | high |
| `pm-scrum-master-promote-or-close-the-5-draft-prs-3713-dispatcher-dev-truth-g-2026-11-22-retry1` | pm-scrum-master | medium |
| `pm-scrum-master-triage-new-issue-3711-dispatcher-signals-promote-dev-truth-g-2026-11-22-retry1` | pm-scrum-master | medium |
| `code-review-reality-server-import-jobs-total-pagelen` | pm-backend | low |
| `pm-backend-add-a-regression-test-for-3975-covering-the-scheduler-s-skip` | pm-backend | high |
| `gh-issue-4026` | pm-security | high |
| `gh-issue-4033` | pm-tech-lead | medium |
| `pm-backend-add-ci-guard-duplicate-migration-prefix-2026-12-10` | pm-devops | high |

## Recently closed

| id | resolution |
|---|---|
| `pm-frontend-triage-vitest-5-major-bump-2026-12-02` | merged via PR #4054 (2026-12-11) |
| `pm-frontend-close-mobile-rn-sync-components-zero-tests-2026-12-11` | merged via PR #4063 (2026-12-11) |

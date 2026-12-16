# Action list — PPT delivery

<sub>Generated: 2026-12-16T04:05:00Z. Source: `action-list.json`. Schema v2 (`depends_on` normalized per T25 / issue #583).</sub>

**Summary:** 113 total · 68 open · 45 in-progress · 0 done.

## Open

| id | owner | priority | action | dep |
|---|---|---|---|---|
| `pm-data-confirm-the-00256-delete-legacy-portfolio-trends-rows-with-end-value-i` | pm-data | high | Confirm the 00256 DELETE (legacy portfolio_trends rows with end_value IS NULL) is acceptable for prod. Record the affec… | none |
| `pm-devops-unblock-mobile-native-cloud-builds` | pm-devops | high | Unblock mobile-native/KMP builds in the cloud runner (issue #2652) — still 5+ open backlog items structurally unclaimab… | none |
| `pm-qa-dev-base-ci-smoke-after-00252-repair-2026-12-12` | pm-qa | high | Smoke dev base CI after the 00252 duplicate-migration repair runbook (PR #4052) lands: observe one green run of backend… | pm-backend 00252 migration repair runbo… |
| `pm-qa-worker-supervision-contract-test-2026-12-04` | pm-qa | high | Author a worker-supervision contract test template for background tasks (panic surfaces as log + metric + optional rest… | none |
| `pm-scrum-master-cloud-runner-kmp-swagger-ui-egress-unblock-2026-11-16` | pm-scrum-master | high | Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share of … | none |
| `pm-scrum-master-decide-whether-4139-closes-the-sso-mod-rs-decomposition-re-measure-mod` | pm-scrum-master | high | Decide whether #4139 closes the sso/mod.rs decomposition. Re-measure mod.rs LoC (366 before this run; threshold below 2… | none |
| `pm-scrum-master-dispatch-the-4-stalled-dependabot-bumps-32d-still-open-4116-4110-through-2026-12-15` | pm-scrum-master | high | Dispatch the 4 stalled dependabot bumps (~32d) + still-open #4116/#4110 through the 2-min auto-approve gate, same caden… | none |
| `pm-scrum-master-rebase-merge-approved-queue-post-cargo-deny-2026-12-11` | pm-scrum-master | high | Rebase & merge the approved PR queue now that cargo-deny is green on dev (#4013 quarantine burn-down, #4016 worker-supe… | pm-backend |
| `pm-scrum-master-reconcile-sprint-status-yaml-flip-quarantine-burndown-pm-security-from` | pm-scrum-master | high | Reconcile sprint-status.yaml: flip quarantine-burndown-pm-security from ready-for-dev to done if registry.toml shows 0 … | none |
| `pm-scrum-master-review-and-merge-open-pr-4133-parallel-expert-review-fixes-across-back` | pm-scrum-master | high | Review and merge open PR #4133 (parallel expert review fixes across backend, web and mobile). It is broad in scope, so … | none |
| `pm-scrum-master-shepherd-the-third-ssors-seam-carve-sso-callback-persistence-seam-now-th-2026-12-15` | pm-scrum-master | high | Shepherd the THIRD sso.rs seam carve (SSO callback-persistence seam, now that #4124 carved pending-session storage and … | none |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-2652-2966-2026-11-24` | pm-devops | high | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structural… | none |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-in-the-cloud-runner-2652-2-2026-11-20` | pm-scrum-master | high | Unblock KMP and swagger-ui egress in the cloud runner (#2652, #2966) | none |
| `pm-scrum-master-unblock-kmp-swagger-ui-egress-2652-2966-2026-11-21` | pm-scrum-master | high | Unblock KMP + swagger-ui egress in the cloud runner (#2652, #2966) — claimable still ≈9/72 | none |
| `pm-scrum-master-unblock-mobile-native-kmp-swagger-ui-egress-in-the-cloud-run-2026-11-22` | pm-scrum-master | high | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structural… | none |
| `pm-scrum-master-verify-pr-4130s-de-quarantined-announcement-tests-lower-the-registry-row-2026-12-15` | pm-scrum-master | high | Verify PR #4130's de-quarantined announcement tests lower the registry row count accordingly (registry.toml should drop… | none |
| `pm-security-audit-3794-worker-tenant-context-2026-12-06` | pm-security | high | Audit the fire-and-forget tokio::spawn report/automation workers from PR #3794 (tracked by #3996) for tenant-context pr… | pm-scrum-master |
| `pm-security-harden-the-dispute-draft-crossuser-leak-regression-pr-4132-added-filedis-2026-12-15` | pm-security | high | Harden the dispute-draft crossuser-leak regression (PR #4132 added FileDisputePageRoute.crossuser-draft.test.tsx 113 Lo… | none |
| `pm-security-security-sweep-of-the-new-sso-sessionsrs-pr-4124-280-loc-audit-pending-s-2026-12-15` | pm-security | high | Security sweep of the new sso/sessions.rs (PR #4124, 280 LoC) — audit pending-session store upper bound per IP/tenant, … | none |
| `pm-security-shepherd-4010-voice-webhook-rls-release-2026-12-06` | pm-security | high | Shepherd PR #4010 (api-handlers voice-webhook RLS no release on error) through merge — security gate: RLS connection mu… | pm-qa |
| `pm-tech-lead-watch-module-graduation-rule-2026-11-30` | pm-tech-lead | high | Define watch-module graduation rule (<800 LoC AND characterization tests AND runs_seen resets to 0 for 14d) — ratify or… | pm-scrum-master |
| `code-review-mobile-native-kmp-create-listing-not-wired` | pm-backend | medium | KMP realtor CreateListingScreen onSubmit is a NotImplementedError stub — form data discarded | none |
| `code-review-mobile-native-kmp-inquiries-response-contract` | pm-backend | medium | mobile-native-kmp InquiriesResponse required page_size mismatches reality-server `limit` — MissingFieldException on eve… | none |
| `pm-backend-address-mobile-native-stubs-2026-11-21` | pm-backend | medium | Address mobile-native stubs: CreateListingScreen onSubmit NotImplementedError + InquiriesResponse page_size/limit contr… | none |
| `pm-backend-resume-quarantine-burndown-gated-pg-lane-2026-12-10` | pm-backend | medium | Resume pm-backend release-248 quarantine burn-down: open a PR that moves the first 10-20 'requires Postgres test DB' ro… | pm-backend-shepherd-4031-canonical-carg… |
| `pm-data-add-sqlx-test-contract-smoke-tests-for-each-analytics-repository-metho` | pm-data | medium | Add sqlx::test contract smoke tests for each analytics repository method (get_trends, record_trend and the comparisons)… | none |
| `pm-data-plan-validation-of-the-not-valid-fk-on-portfolio-trends-metric-name-po` | pm-data | medium | Plan validation of the NOT VALID FK on portfolio_trends.metric_name -> portfolio_metric_catalog. Query for existing fre… | none |
| `pm-data-re-check-whether-the-100-row-cap-on-portfolio-analytics-and-reality-my` | pm-data | medium | Re-check whether the 100-row cap on portfolio analytics and Reality MyListings is still open, and whether total_count i… | none |
| `pm-devops-open-a-fresh-cloud-runner-kmp-egress-tracking-issue-per-the-track3-mob-2026-12-14` | pm-devops | medium | Open a fresh cloud-runner KMP egress tracking issue per the track3-mobile-native-rescope-out.md re-entry trigger (old #… | none |
| `pm-integration-update-utoipa-voice-oauth-responses-2026-12-08` | pm-integration | medium | Update utoipa responses for /webhooks/voice/oauth/exchange and /refresh (400 OAuthError, 503), then regenerate the Type… | gh-issue-4026 |
| `pm-qa-confirm-non-kmp-medium-confidence-2026-11-09` | pm-qa | medium | QA audit: non-mobile-native backlog items with confidence=medium need a one-shot verification step before Phase 3 can p… | none |
| `pm-scrum-master-audit-the-fire-and-forget-workers-now-that-4129-supervised-syndication-d-2026-12-15` | pm-scrum-master | medium | Audit the fire-and-forget workers now that #4129 supervised syndication_drain: list every other spawn site, confirm eac… | none |
| `pm-scrum-master-carry-over-from-2026-12-15-dispatch-the-stalled-dependabot-bumps-and-4` | pm-scrum-master | medium | Carry over from 2026-12-15: dispatch the stalled dependabot bumps and #4116/#4110 through the auto-approve gate, and pi… | none |
| `pm-scrum-master-close-out-the-mark-the-two-mobile-native-disposition-action-list-items-d-2026-12-15` | pm-scrum-master | medium | Close out the 'mark the two mobile-native disposition action-list items done' row now that track-3 is formally rescoped… | none |
| `pm-scrum-master-decompose-watch-sso-financial-lease-llm-2026-12-06` | pm-scrum-master | medium | Continue Track-1 watch-module decomposition — sso / financial / lease / llm_document, one per PR, behavior-preserving. … | pm-backend |
| `pm-scrum-master-resolve-4034-stalled-pr-follow-up-2026-12-11` | pm-scrum-master | medium | Resolve stalled-pr follow-up issue #4034 (PR #3987 sprint-status counter update quarantined by SLA) — reopen with curre… | pm-backend |
| `pm-scrum-master-start-the-next-watch-module-seam-on-lease-lease-abstraction-rs-253-lin` | pm-scrum-master | medium | Start the next watch-module seam on lease (lease_abstraction.rs 253-line churn, now a hotspot) and on financial/llm_doc… | none |
| `pm-scrum-master-watch-migration-collision-retry-cluster-4006-4018-4019-4024-4025-712d-ca-2026-12-15` | pm-scrum-master | medium | Watch migration-collision retry cluster (#4006/#4018/#4019/#4024/#4025, 7–12d, carbon-copies) — pick one canonical PR, … | none |
| `pm-security-plan-the-2-pm-security-owned-rls-penetration-quarantine-rows-unchanged-s-2026-12-15` | pm-security | medium | Plan the 2 pm-security-owned RLS/penetration quarantine rows (unchanged since the 2026-12-06 role run) for a dedicated … | none |
| `pm-security-quarantine-burn-rls-penetration-2026-12-06` | pm-security | medium | Plan the 2 pm-security-owned rows in .github/quarantine/registry.toml (RLS/penetration coverage) burn-down ahead of the… | pm-qa |
| `pm-security-submit-overwrite-semantics-2026-11-25` | pm-security | medium | Fix submit overwrite semantics on person_month_submissions: ON CONFLICT DO UPDATE lets a co-resident overwrite another … | pm-product |
| `pm-security-sweep-all-pm-call-error-paths-outside-sso-for-the-typed-400-sanitize-pat-2026-12-15` | pm-security | medium | Sweep all PM-call error paths outside SSO for the typed-400/sanitize pattern (#4125 sso/mobile/exchange/sync + #4127 re… | none |
| `pm-tech-lead-draft-pr-surge-audit-2026-11-30` | pm-tech-lead | medium | Draft-PR surge audit — 11 drafts open, 5 in last 2h; confirm these are legitimate dispatcher auto-opens, not a verdict=… | dispatcher owner |
| `code-review-api-handlers-verify-email-token-nonatomic-consume` | pm-backend | low | api handlers verify email token nonatomic consume | none |
| `code-review-mobile-native-kmp-http-client-no-timeout` | pm-backend | low | Shared Ktor HttpClient has no HttpTimeout - mobile API calls can hang indefinitely | none |
| `code-review-mobile-native-kmp-my-listings-pagination-cap` | pm-backend | low | Reality mobile MyListings + portfolio analytics silently cap at 100 listings (no pagination) | none |
| `code-review-mobile-native-kmp-sso-error-body-unguarded` | pm-backend | low | KMP realtor SSO error-body parsing is unguarded — crashes on non-JSON response | none |
| `code-review-ppt-web-core-analytics-datalayer-collision` | pm-backend | low | ppt web core analytics datalayer collision | none |
| `code-review-ppt-web-core-cmd-palette-recent-leak` | pm-backend | low | ppt web core cmd palette recent leak | none |
| `code-review-ppt-web-core-financial-query-no-error-retry1` | pm-backend | low | [DUPLICATE-ALREADY-ON-DEV] ppt web core financial query no error [retry 1/2 of failed code-review-ppt-web-core-financia… | none |
| `code-review-ppt-web-core-iot-ws-token-in-url` | pm-backend | low | ppt web core iot ws token in url | none |
| `code-review-ppt-web-ui-facilities-hardcoded-i18n-retry2` | pm-tech-lead | low | [STALE: facilities UI already fully i18n (174 keys x6 locales) — verified by implementer] ppt web ui facilities hardcod… | none |
| `code-review-ppt-web-ui-suggested-q-hardcoded-en-retry1` | pm-backend | low | [DUPLICATE-ALREADY-ON-DEV] ppt web ui suggested q hardcoded en [retry 1/2 of failed code-review-ppt-web-ui-suggested-q-… | none |
| `code-review-price-map-mode-unvalidated-retry1` | pm-backend | low | [DUPLICATE-ALREADY-ON-DEV] price map mode unvalidated [retry 1/2 of failed code-review-price-map-mode-unvalidated] | none |
| `code-review-reality-server-alert-workers-unsupervised` | pm-backend | low | reality server alert workers unsupervised | none |
| `code-review-reality-server-articles-offset-uncapped` | pm-backend | low | reality server articles offset uncapped | none |
| `code-review-reality-server-favorite-alerts-no-tests` | pm-qa | low | reality server favorite alerts no tests | none |
| `code-review-reality-server-inquiry-list-offset-overflow` | pm-backend | low | reality server inquiry list offset overflow | none |
| `code-review-reality-server-sso-error-detail-leak` | pm-backend | low | reality server sso error detail leak | none |
| `code-review-reality-server-sso-pending-state-in-memory` | pm-backend | low | reality server sso pending state in memory | none |
| `code-review-reality-server-sso-token-cache-no-invalidate` | pm-security | low | reality server sso token cache no invalidate | none |
| `code-review-reality-web-compare-button-i18n-retry2` | pm-backend | low | [DUP: resolved by ab98ecf (comparison-i18n-gap); no remaining work] reality web compare button i18n [retry 2/2 of faile… | none |
| `code-review-reality-web-comparison-tray-i18n-retry2` | pm-backend | low | [DUP: resolved by ab98ecf (comparison-i18n-gap); no remaining work] reality web comparison tray i18n [retry 2/2 of fail… | none |
| `pm-data-audit-retention-and-pii-for-workflow-automation-logs-trigger-data-and` | pm-data | low | Audit retention and PII for workflow_automation_logs.trigger_data and report-execution history. Check whether the false… | none |
| `pm-data-propose-an-optional-product-usage-kpi-story-announcement-read-and-ackn` | pm-data | low | Propose an optional product-usage KPI story (announcement read and acknowledge rates, onboarding completion, notificati… | none |
| `pm-scrum-master-re-check-the-kmp-cloud-runner-blockers-2652-2966-and-decide-whether-to-u-2026-12-09` | pm-scrum-master | low | Re-check the KMP cloud-runner blockers (#2652, #2966) and decide whether to unblock the 4 mobile-native items | none |
| `pm-security-promote-the-record-trend-typed-400-4127-into-a-cross-server-policy-any-u-2026-12-15` | pm-security | low | Promote the record_trend typed-400 (#4127) into a cross-server policy — any 'unknown FK' from a validated input must be… | none |
| `repeated-churn-backend/servers/reality-server/src/routes/sso/tests.rs` | pm-tech-lead | low | reality-server routes/sso/tests.rs: runs_seen=2 across routine runs (instability proxy post test-lift) | none |

## In progress

| id | owner | priority | action |
|---|---|---|---|
| `gh-issue-4026` | pm-security | high | ci: cargo-deny red on all backend PRs — serde_json advisories + yanked pin-project-lite (blocks merge pipeline) (Closes… |
| `pm-backend-add-a-regression-test-for-3975-covering-the-scheduler-s-skip` | pm-backend | high | Add a regression test for #3975, covering the scheduler's Skip missed-tick behavior in build_ticker (backend/servers/ap… |
| `pm-backend-add-ci-guard-duplicate-migration-prefix-2026-12-10` | pm-devops | high | Add a backend.yml early-stage CI guard that fails the workflow when two files under backend/crates/db/migrations/ share… |
| `pm-data-hardening-burndown-series-2026-11-28` | pm-devops | high | Add a machine-readable Hardening burn-down series (date, workstream, rows_total, rows_deleted, rows_converted_to_gated_… |
| `pm-data-notification-group-retention-2026-11-28` | pm-backend | high | Define grouped-notification retention/reset semantics for nil-id event-type groups (#3863 aftermath); record pre/post-#… |
| `pm-frontend-promote-drafts-3714-ppt-web-date-number-locale-formatters-an-2026-11-22-retry1` | pm-frontend | high | Promote drafts #3714 (ppt-web date/number locale formatters) and #3715 (ppt-web native confirm dialogs) to ready-for-re… |
| `pm-qa-backfill-p1-regression-tests-from-3985-map-2026-12-12` | pm-qa | high | Back-fill the 35 untested P1 regression tests catalogued in docs/validation/fix-to-test-map-pr-3985.md (insurance authz… |
| `pm-qa-launch-w1-quarantine-burndown-batch-2026-12-12` | pm-qa | high | Launch W1 of the 2026-12-04 quarantine weekly slice plan (docs/process/triage/2026-12-04-quarantine-burndown-slice-plan… |
| `pm-scrum-master-3612-supersede-check-2026-11-19-retry1` | pm-scrum-master | high | Decide fate of #3612 (paginate agency import history): #3610 fixed total; confirm if #3612 still adds page/offset or cl… |
| `pm-scrum-master-continue-the-quarantine-burn-down-convert-the-pm-backend-req-retry1` | pm-scrum-master | high | Continue the quarantine burn-down: convert the pm-backend 'requires Postgres' rows to a gated integration lane and dele… |
| `pm-scrum-master-listings-rs-merge-sequence-2026-11-19-retry1` | pm-scrum-master | high | Sequence listings.rs PRs: rebase #3617 (record_view existence + per-IP throttle) and #3628 (suggestions region seed); m… |
| `pm-scrum-master-map-hardening-prs-to-counters-2026-11-28` | pm-tech-lead | high | Map merged hardening PRs to modules-under-watch and quarantine-burndown counters and update sprint-status.yaml |
| `pm-scrum-master-merge-dispatcher-drafts-3891-3893-2026-11-28-retry1` | pm-security | high | Review and merge dispatcher drafts #3891, #3892 and #3893 (listings.rs db-error leak first) [retry 1/2 of failed pm-scr… |
| `pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2026-11-21-retry1` | pm-scrum-master | high | Sweep the new push/ and voice_webhooks/ child modules for the RLS-before-verify ordering bug that survived the split [r… |
| `code-review-ppt-web-core-logout-purge-disputes-leases-iot-retry1` | pm-security | medium | ppt web core logout purge disputes leases iot [retry 1/2 of failed code-review-ppt-web-core-logout-purge-disputes-lease… |
| `code-review-ppt-web-ui-community-wired-nonfunctional-retry1` | pm-backend | medium | ppt web ui community wired nonfunctional [retry 1/2 of failed code-review-ppt-web-ui-community-wired-nonfunctional] |
| `gh-issue-3834` | pm-tech-lead | medium | Follow-up: guest-report submission dates hardcoded to en-GB despite full i18n (PR #3816) (Closes #3834) |
| `gh-issue-3941` | pm-tech-lead | medium | stalled-pr: code-review-mobile-rn-helpcenter-content-hardcoded-english (approved PR #3916 — non-mechanical conflict) (C… |
| `gh-issue-4033` | pm-tech-lead | medium | Follow-up: QR scan contact & building_access payloads have no wired consumer — silent no-op (PR #3957) (Closes #4033) |
| `pm-scrum-master-promote-or-close-the-5-draft-prs-3713-dispatcher-dev-truth-g-2026-11-22-retry1` | pm-scrum-master | medium | Promote-or-close the 5 draft PRs (#3713 dispatcher dev-truth guard, #3714 ppt-web date/number locale, #3715 ppt-web nat… |
| `pm-scrum-master-triage-new-issue-3711-dispatcher-signals-promote-dev-truth-g-2026-11-22-retry1` | pm-scrum-master | medium | Triage new issue #3711 (dispatcher signals-promote dev-truth guard follow-up) into the dispatcher-reliability track [re… |
| `code-review-ai-ocr-rls-bypass-pattern` | pm-tech-lead | low | ai ocr rls bypass pattern |
| `code-review-api-core-authz-require-perm-fail-open` | pm-backend | low | api core authz require perm fail open |
| `code-review-api-core-digest-sweep-lock-release-leak-retry1` | pm-tech-lead | low | release_digest_sweep returns a failed-unlock connection to the pool (advisory-lock leak) [retry 1/2 of failed code-revi… |
| `code-review-api-core-digest-worker-no-replica-claim` | pm-backend | low | api core digest worker no replica claim |
| `code-review-api-core-idempotency-tx-across-handler` | pm-backend | low | [NEEDS-RESCOPE: confirmed real bug; true fix needs a db-migration slice (pending-claim ledger) + #[sqlx::test] w/ Postg… |
| `code-review-api-handlers-install-empty-cred-default` | pm-backend | low | api handlers install empty cred default |
| `code-review-api-handlers-install-webhook-example-url` | pm-backend | low | api handlers install webhook example url |
| `code-review-api-handlers-summarize-discards-persist-err` | pm-backend | low | api handlers summarize discards persist err |
| `code-review-api-handlers-tenant-config-rls-clear-swallowed` | pm-backend | low | api handlers tenant config rls clear swallowed |
| `code-review-mobile-rn-fault-category-i18n` | pm-backend | low | mobile rn fault category i18n |
| `code-review-mobile-rn-list-search-placeholders-i18n` | pm-backend | low | mobile rn list search placeholders i18n |
| `code-review-mobile-rn-untested-nfc-credentials` | pm-tech-lead | low | mobile rn untested nfc credentials |
| `code-review-ppt-web-core-route-auth-guard-gap` | pm-security | low | ppt web core route auth guard gap |
| `code-review-ppt-web-core-websocket-prod-console` | pm-backend | low | ppt web core websocket prod console |
| `code-review-ppt-web-core-ws-stale-token-on-refresh` | pm-backend | low | ppt web core ws stale token on refresh |
| `code-review-ppt-web-ui-bookfacility-silent-availability` | pm-backend | low | ppt web ui bookfacility silent availability |
| `code-review-ppt-web-ui-financial-feature-no-i18n` | pm-backend | low | ppt web ui financial feature no i18n |
| `code-review-ppt-web-ui-templatelibrary-silent-mutation-fail` | pm-backend | low | ppt web ui templatelibrary silent mutation fail |
| `code-review-reality-server-import-jobs-total-pagelen` | pm-backend | low | reality server import jobs total pagelen |
| `code-review-reality-server-members-noauth` | pm-security | low | reality server members noauth |
| `code-review-reality-web-layoutsections-dup-key` | pm-backend | low | reality web layoutsections dup key |
| `pm-integration-notification-retention-contract-2026-11-29` | pm-integration | low | Verify #3911 nil-id notification-group retention + cohort metric — check for wire-contract changes or backfill needs |
| `stalled-review-pr-3830` | pm-tech-lead | low | Stalled review: PR #3830 chore(deps) gradle-minor-patch bump (8d, no reviewDecision) |
| `stalled-review-pr-3987` | pm-tech-lead | low | PR #3987 (sprint-status counters update) stalled 8d, bot-comment only |

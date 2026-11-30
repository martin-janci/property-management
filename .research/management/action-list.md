# Action list — delivery backlog

<sub>Generated: 2026-11-30T04:13:21Z</sub>

- **Open:** 59
- **In-progress:** 35
- **Done:** 0
- **Failed:** 0

| ID | Priority | Owner | Action | Dep | Status | Deadline |
|----|----------|-------|--------|-----|--------|----------|
| `pm-data-hardening-burndown-series-2026-11-28` | high | `pm-devops` | Add a machine-readable Hardening burn-down series (date, workstream, rows_total, rows_deleted, rows_converted_to_gated_lane, due_bumps) generated from .github/quarantine/registry.toml and appended daily | none | in-progress | — |
| `pm-data-notification-group-retention-2026-11-28` | high | `pm-backend` | Define grouped-notification retention/reset semantics for nil-id event-type groups (#3863 aftermath); record pre/post-#3863 cutoff for notification-group metrics | none | in-progress | — |
| `pm-frontend-promote-drafts-3714-ppt-web-date-number-locale-formatters-an-2026-11-22-retry1` | high | `pm-frontend` | Promote drafts #3714 (ppt-web date/number locale formatters) and #3715 (ppt-web native confirm dialogs) to ready-for-review within 48h — both are from the 2026-11-19/20 action-list and are the only non-i18n frontend drafts in flight [retry 1/2 of failed pm-frontend-promote-drafts-3714-ppt-web-date-number-locale-formatters-an-2026-11-22] | - | in-progress | — |
| `pm-scrum-master-3612-supersede-check-2026-11-19-retry1` | high | `pm-scrum-master` | Decide fate of #3612 (paginate agency import history): #3610 fixed total; confirm if #3612 still adds page/offset or close as superseded [retry 1/2 of failed pm-scrum-master-3612-supersede-check-2026-11-19] | - | in-progress | — |
| `pm-scrum-master-land-the-2026-12-01-i18n-warn-error-lint-flip-burn-down-merg-2026-11-22` | high | `pm-scrum-master` | Land the 2026-12-01 i18n warn→error lint-flip burn-down: merge or close the 10+ open `code-review-*-i18n-retry1` items + drafts #3676/#3677 within 9 days | none | in-progress | — |
| `pm-scrum-master-listings-rs-merge-sequence-2026-11-19-retry1` | high | `pm-scrum-master` | Sequence listings.rs PRs: rebase #3617 (record_view existence + per-IP throttle) and #3628 (suggestions region seed); merge #3617 first (security-flavored) [retry 1/2 of failed pm-scrum-master-listings-rs-merge-sequence-2026-11-19] | - | in-progress | — |
| `pm-scrum-master-map-hardening-prs-to-counters-2026-11-28` | high | `pm-tech-lead` | Map merged hardening PRs to modules-under-watch and quarantine-burndown counters and update sprint-status.yaml | none | in-progress | — |
| `pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2026-11-21-retry1` | high | `pm-scrum-master` | Sweep the new push/ and voice_webhooks/ child modules for the RLS-before-verify ordering bug that survived the split [retry 1/2 of failed pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2026-11-21] | - | in-progress | — |
| `code-review-ppt-web-core-logout-purge-disputes-leases-iot-retry1` | medium | `pm-security` | ppt web core logout purge disputes leases iot [retry 1/2 of failed code-review-ppt-web-core-logout-purge-disputes-leases-iot] | none | in-progress | — |
| `code-review-ppt-web-ui-community-wired-nonfunctional-retry1` | medium | `pm-backend` | ppt web ui community wired nonfunctional [retry 1/2 of failed code-review-ppt-web-ui-community-wired-nonfunctional] | - | in-progress | — |
| `gh-issue-3834` | medium | `pm-tech-lead` | Follow-up: guest-report submission dates hardcoded to en-GB despite full i18n (PR #3816) (Closes #3834) | - | in-progress | — |
| `gh-issue-3941` | medium | `pm-tech-lead` | stalled-pr: code-review-mobile-rn-helpcenter-content-hardcoded-english (approved PR #3916 — non-mechanical conflict) (Closes #3941) | - | in-progress | — |
| `pm-scrum-master-promote-or-close-the-5-draft-prs-3713-dispatcher-dev-truth-g-2026-11-22-retry1` | medium | `pm-scrum-master` | Promote-or-close the 5 draft PRs (#3713 dispatcher dev-truth guard, #3714 ppt-web date/number locale, #3715 ppt-web native confirm dialogs, #3676/#3677 mobile-rn i18n) [retry 1/2 of failed pm-scrum-master-promote-or-close-the-5-draft-prs-3713-dispatcher-dev-truth-g-2026-11-22] | - | in-progress | — |
| `pm-scrum-master-triage-new-issue-3711-dispatcher-signals-promote-dev-truth-g-2026-11-22-retry1` | medium | `pm-scrum-master` | Triage new issue #3711 (dispatcher signals-promote dev-truth guard follow-up) into the dispatcher-reliability track [retry 1/2 of failed pm-scrum-master-triage-new-issue-3711-dispatcher-signals-promote-dev-truth-g-2026-11-22] | - | in-progress | — |
| `code-review-ai-ocr-rls-bypass-pattern` | low | `pm-tech-lead` | ai ocr rls bypass pattern | - | in-progress | — |
| `code-review-api-core-authz-require-perm-fail-open` | low | `pm-backend` | api core authz require perm fail open | - | in-progress | — |
| `code-review-api-core-digest-sweep-lock-release-leak-retry1` | low | `pm-tech-lead` | release_digest_sweep returns a failed-unlock connection to the pool (advisory-lock leak) [retry 1/2 of failed code-review-api-core-digest-sweep-lock-release-leak] | - | in-progress | — |
| `code-review-api-core-digest-worker-no-replica-claim` | low | `pm-backend` | api core digest worker no replica claim | none | in-progress | — |
| `code-review-api-core-idempotency-tx-across-handler` | low | `pm-backend` | [NEEDS-RESCOPE: confirmed real bug; true fix needs a db-migration slice (pending-claim ledger) + #[sqlx::test] w/ Postgres — out of rust-backend scope] api core idempotency tx across handler | none | in-progress | — |
| `code-review-api-handlers-install-empty-cred-default` | low | `pm-backend` | api handlers install empty cred default | - | in-progress | — |
| `code-review-api-handlers-install-webhook-example-url` | low | `pm-backend` | api handlers install webhook example url | - | in-progress | — |
| `code-review-api-handlers-summarize-discards-persist-err` | low | `pm-backend` | api handlers summarize discards persist err | none | in-progress | — |
| `code-review-api-handlers-tenant-config-rls-clear-swallowed` | low | `pm-backend` | api handlers tenant config rls clear swallowed | none | in-progress | — |
| `code-review-mobile-rn-fault-category-i18n` | low | `pm-backend` | mobile rn fault category i18n | - | in-progress | — |
| `code-review-mobile-rn-list-search-placeholders-i18n` | low | `pm-backend` | mobile rn list search placeholders i18n | none | in-progress | — |
| `code-review-mobile-rn-untested-nfc-credentials` | low | `pm-tech-lead` | mobile rn untested nfc credentials | - | in-progress | — |
| `code-review-ppt-web-core-route-auth-guard-gap` | low | `pm-security` | ppt web core route auth guard gap | - | in-progress | — |
| `code-review-ppt-web-core-websocket-prod-console` | low | `pm-backend` | ppt web core websocket prod console | - | in-progress | — |
| `code-review-ppt-web-core-ws-stale-token-on-refresh` | low | `pm-backend` | ppt web core ws stale token on refresh | - | in-progress | — |
| `code-review-ppt-web-ui-bookfacility-silent-availability` | low | `pm-backend` | ppt web ui bookfacility silent availability | none | in-progress | — |
| `code-review-ppt-web-ui-financial-feature-no-i18n` | low | `pm-backend` | ppt web ui financial feature no i18n | - | in-progress | — |
| `code-review-ppt-web-ui-templatelibrary-silent-mutation-fail` | low | `pm-backend` | ppt web ui templatelibrary silent mutation fail | - | in-progress | — |
| `code-review-reality-server-members-noauth` | low | `pm-security` | reality server members noauth | - | in-progress | — |
| `code-review-reality-web-layoutsections-dup-key` | low | `pm-backend` | reality web layoutsections dup key | none | in-progress | — |
| `pm-integration-notification-retention-contract-2026-11-29` | low | `pm-integration` | Verify #3911 nil-id notification-group retention + cohort metric — check for wire-contract changes or backfill needs | none | in-progress | — |
| `gh-issue-3963` | high | `pm-security` | cargo-deny advisories FAILED on all backend PRs — curve25519-dalek 4.1.3 (RUSTSEC) not on deny.toml ignore list (Closes #3963) | - | open | — |
| `pm-devops-unblock-mobile-native-cloud-builds` | high | `pm-devops` | Unblock mobile-native/KMP builds in the cloud runner (issue #2652) — still 5+ open backlog items structurally unclaimable in cloud; now compounded by #2966 so claimable=9/72 (buffer-low) | none | open | — |
| `pm-scrum-master-cloud-runner-kmp-swagger-ui-egress-unblock-2026-11-16` | high | `pm-scrum-master` | Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share of the backlog, and backend security PRs cannot compile. | none | open | — |
| `pm-scrum-master-promote-hotspot-refactor-plans-2026-11-30` | high | `pm-scrum-master` | Promote refactor-listings-rs-hotspot + refactor-notification-rs-hotspot to score ≥3 so Phase 3 writes split plans — both patched iteratively without a decomposition commitment | none | open | — |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-2652-2966-2026-11-24` | high | `pm-devops` | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurally unclaimable. | none | open | — |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-in-the-cloud-runner-2652-2-2026-11-20` | high | `pm-scrum-master` | Unblock KMP and swagger-ui egress in the cloud runner (#2652, #2966) | none | open | — |
| `pm-scrum-master-unblock-kmp-swagger-ui-egress-2652-2966-2026-11-21` | high | `pm-scrum-master` | Unblock KMP + swagger-ui egress in the cloud runner (#2652, #2966) — claimable still ≈9/72 | none | open | — |
| `pm-scrum-master-unblock-mobile-native-kmp-swagger-ui-egress-in-the-cloud-run-2026-11-22` | high | `pm-scrum-master` | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurally unclaimable | none | open | — |
| `pm-tech-lead-watch-module-graduation-rule-2026-11-30` | high | `pm-tech-lead` | Define watch-module graduation rule (<800 LoC AND characterization tests AND runs_seen resets to 0 for 14d) — ratify or counter never ticks | pm-scrum-master | open | — |
| `code-review-mobile-native-kmp-create-listing-not-wired` | medium | `pm-backend` | KMP realtor CreateListingScreen onSubmit is a NotImplementedError stub — form data discarded | none | open | — |
| `code-review-mobile-native-kmp-inquiries-response-contract` | medium | `pm-backend` | mobile-native-kmp InquiriesResponse required page_size mismatches reality-server `limit` — MissingFieldException on every real /inquiries + /realtors/inquiries call | none | open | — |
| `pm-backend-address-mobile-native-stubs-2026-11-21` | medium | `pm-backend` | Address mobile-native stubs: CreateListingScreen onSubmit NotImplementedError + InquiriesResponse page_size/limit contract mismatch + Ktor HttpTimeout default. Package as one KMP PR per issue once #2652 egress unblocks | none | open | — |
| `pm-qa-confirm-non-kmp-medium-confidence-2026-11-09` | medium | `pm-qa` | QA audit: non-mobile-native backlog items with confidence=medium need a one-shot verification step before Phase 3 can promote them | none | open | — |
| `pm-scrum-master-dedupe-action-list-kmp-variants-2026-11-30` | medium | `pm-scrum-master` | Dedupe action-list rows for KMP cloud-runner unblock — 5 pm-scrum-master-* variants saturate top-5 priority slots; collapse to canonical pm-devops row | none | open | — |
| `pm-security-submit-overwrite-semantics-2026-11-25` | medium | `pm-security` | Fix submit overwrite semantics on person_month_submissions: ON CONFLICT DO UPDATE lets a co-resident overwrite another resident's pending proposal and rewrites submitted_by. Decide: reject or audit trail; cover with test. | pm-product | open | — |
| `pm-tech-lead-draft-pr-surge-audit-2026-11-30` | medium | `pm-tech-lead` | Draft-PR surge audit — 11 drafts open, 5 in last 2h; confirm these are legitimate dispatcher auto-opens, not a verdict=changes retry loop | dispatcher owner | open | — |
| `code-review-api-core-accounting-currency-blind-match` | low | `pm-backend` | api core accounting currency blind match | - | open | — |
| `code-review-api-core-api-call-client-build-panic` | low | `pm-backend` | api core api call client build panic | - | open | — |
| `code-review-api-core-bg-workers-unsupervised` | low | `pm-backend` | api core bg workers unsupervised | - | open | — |
| `code-review-api-core-pkce-nonconst-cmp` | low | `pm-backend` | api core pkce nonconst cmp | - | open | — |
| `code-review-api-core-registry-rebuilt-per-exec` | low | `pm-backend` | api core registry rebuilt per exec | - | open | — |
| `code-review-api-core-scheduler-burst-ticks` | low | `pm-backend` | api core scheduler burst ticks | - | open | — |
| `code-review-api-core-scheduler-no-panic-isolation` | low | `pm-backend` | api core scheduler no panic isolation | - | open | — |
| `code-review-api-core-stmt-upload-no-tx` | low | `pm-backend` | api core stmt upload no tx | - | open | — |
| `code-review-api-core-syndication-worker-missing` | low | `pm-backend` | api core syndication worker missing | - | open | — |
| `code-review-api-core-voice-device-err-swallowed` | low | `pm-backend` | api core voice device err swallowed | - | open | — |
| `code-review-api-core-workflow-email-noop-success` | low | `pm-backend` | api core workflow email noop success | - | open | — |
| `code-review-api-core-workflow-notify-noop-success` | low | `pm-backend` | api core workflow notify noop success | - | open | — |
| `code-review-mobile-native-kmp-http-client-no-timeout` | low | `pm-backend` | Shared Ktor HttpClient has no HttpTimeout - mobile API calls can hang indefinitely | none | open | — |
| `code-review-mobile-native-kmp-my-listings-pagination-cap` | low | `pm-backend` | Reality mobile MyListings + portfolio analytics silently cap at 100 listings (no pagination) | none | open | — |
| `code-review-mobile-native-kmp-sso-error-body-unguarded` | low | `pm-backend` | KMP realtor SSO error-body parsing is unguarded — crashes on non-JSON response | none | open | — |
| `code-review-mobile-rn-docdetail-alert-i18n` | low | `pm-backend` | mobile rn docdetail alert i18n | - | open | — |
| `code-review-mobile-rn-feedback-diag-i18n` | low | `pm-backend` | mobile rn feedback diag i18n | - | open | — |
| `code-review-mobile-rn-helpcenter-content-hardcoded-english` | low | `pm-backend` | HelpCenter.ts FAQ content + category labels hardcoded English — sk/cs/de/pl/hu users see localized nav around an English FAQ list | - | open | — |
| `code-review-mobile-rn-i18n-hardcoded-strings` | low | `pm-tech-lead` | mobile rn i18n hardcoded strings | - | open | — |
| `code-review-mobile-rn-nfc-explicit-id-no-expiry` | low | `pm-backend` | mobile rn nfc explicit id no expiry | - | open | — |
| `code-review-mobile-rn-voice-module-unwired` | low | `pm-tech-lead` | mobile rn voice module unwired | - | open | — |
| `code-review-mobile-rn-widget-silent-error-swallow` | low | `pm-backend` | mobile rn widget silent error swallow | - | open | — |
| `code-review-mobile-rn-widgetsettings-i18n` | low | `pm-backend` | mobile rn widgetsettings i18n | - | open | — |
| `code-review-ppt-web-core-api-401-handler-no-trycatch` | low | `pm-backend` | ppt web core api 401 handler no trycatch | - | open | — |
| `code-review-ppt-web-ui-documents-hardcoded-sk` | low | `pm-tech-lead` | ppt web ui documents hardcoded sk | - | open | — |
| `code-review-ppt-web-ui-faultlist-no-i18n` | low | `pm-tech-lead` | ppt web ui faultlist no i18n | - | open | — |
| `code-review-ppt-web-ui-faulttimeline-no-i18n` | low | `pm-tech-lead` | ppt web ui faulttimeline no i18n | - | open | — |
| `code-review-ppt-web-ui-faulttimeline-rating-repeat-crash` | low | `pm-backend` | ppt web ui faulttimeline rating repeat crash | - | open | — |
| `code-review-ppt-web-ui-paymentmatch-no-i18n` | low | `pm-tech-lead` | ppt web ui paymentmatch no i18n | - | open | — |
| `code-review-ppt-web-ui-paymentmatch-silent-err` | low | `pm-backend` | ppt web ui paymentmatch silent err | - | open | — |
| `code-review-ppt-web-ui-registry-full-page-reload` | low | `pm-backend` | ppt web ui registry full page reload | - | open | — |
| `code-review-ppt-web-ui-registry-hard-nav-reload` | low | `pm-tech-lead` | ppt web ui registry hard nav reload | - | open | — |
| `code-review-ppt-web-ui-registry-i18n-hardcoded` | low | `pm-tech-lead` | ppt web ui registry i18n hardcoded | - | open | — |
| `code-review-ppt-web-ui-registry-silent-mutation-error` | low | `pm-backend` | ppt web ui registry silent mutation error | - | open | — |
| `code-review-ppt-web-ui-registry-silent-mutation-fail-retry2` | low | `pm-backend` | ppt web ui registry silent mutation fail [retry 2/2 of failed code-review-ppt-web-ui-registry-silent-mutation-fail] | - | open | — |
| `code-review-ppt-web-ui-vote-create-non-atomic-orphan` | low | `pm-backend` | ppt web ui vote create non atomic orphan | - | open | — |
| `code-review-reality-server-realtors-err-string-status` | low | `pm-backend` | reality server realtors err string status | - | open | — |
| `code-review-reality-web-compare-button-i18n-retry1` | low | `pm-backend` | [DUP: resolved by ab98ecf (comparison-i18n-gap); no remaining work] reality web compare button i18n [retry 1/2 of failed code-review-reality-web-compare-button-i18n] | - | open | — |
| `code-review-reality-web-compare-url-unvalidated-body` | low | `pm-backend` | reality web compare url unvalidated body | - | open | — |
| `code-review-reality-web-comparison-tray-i18n-retry1` | low | `pm-backend` | [DUP: resolved by ab98ecf (comparison-i18n-gap); no remaining work] reality web comparison tray i18n [retry 1/2 of failed code-review-reality-web-comparison-tray-i18n] | - | open | — |
| `code-review-reality-web-listing-grid-empty-i18n-retry1` | low | `pm-backend` | [DUP: resolved by ab98ecf (comparison-i18n-gap); no remaining work] reality web listing grid empty i18n [retry 1/2 of failed code-review-reality-web-listing-grid-empty-i18n] | - | open | — |
| `refactor-listings-rs-hotspot` | low | `pm-tech-lead` | churn: backend/servers/api-server/src/routes/listings.rs (625 lines churned, 2 touches this run) | - | open | — |
| `refactor-notification-rs-hotspot` | low | `pm-tech-lead` | churn: backend/servers/api-server/src/services/notification.rs (508 lines, 3 touches, runs_seen=2) | - | open | — |

# Action list — generated 2026-12-28T04:06:22Z

Open items: 65 · Total: 150

| ID | Action | Owner | Priority | Status |
|---|---|---|---|---|
| `code-review-mobile-native-kmp-create-listing-not-wired` | KMP realtor CreateListingScreen onSubmit is a NotImplementedError stub — form data discarded | pm-backend | medium | open |
| `code-review-mobile-native-kmp-inquiries-response-contract` | mobile-native-kmp InquiriesResponse required page_size mismatches reality-server `limit` — MissingFieldException on ever | pm-backend | medium | open |
| `code-review-mobile-native-kmp-http-client-no-timeout` | Shared Ktor HttpClient has no HttpTimeout - mobile API calls can hang indefinitely | pm-backend | low | open |
| `code-review-mobile-native-kmp-my-listings-pagination-cap` | Reality mobile MyListings + portfolio analytics silently cap at 100 listings (no pagination) | pm-backend | low | open |
| `code-review-mobile-native-kmp-sso-error-body-unguarded` | KMP realtor SSO error-body parsing is unguarded — crashes on non-JSON response | pm-backend | low | open |
| `pm-qa-confirm-non-kmp-medium-confidence-2026-11-09` | QA audit: non-mobile-native backlog items with confidence=medium need a one-shot verification step before Phase 3 can pr | pm-qa | medium | open |
| `pm-scrum-master-cloud-runner-kmp-swagger-ui-egress-unblock-2026-11-16` | Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share of t | pm-scrum-master | high | open |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-in-the-cloud-runner-2652-2-2026-11-20` | Unblock KMP and swagger-ui egress in the cloud runner (#2652, #2966) | pm-scrum-master | high | open |
| `pm-backend-address-mobile-native-stubs-2026-11-21` | Address mobile-native stubs: CreateListingScreen onSubmit NotImplementedError + InquiriesResponse page_size/limit contra | pm-backend | medium | open |
| `pm-scrum-master-unblock-kmp-swagger-ui-egress-2652-2966-2026-11-21` | Unblock KMP + swagger-ui egress in the cloud runner (#2652, #2966) — claimable still ≈9/72 | pm-scrum-master | high | open |
| `pm-scrum-master-unblock-mobile-native-kmp-swagger-ui-egress-in-the-cloud-run-2026-11-22` | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurall | pm-scrum-master | high | open |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-2652-2966-2026-11-24` | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structurall | pm-devops | high | open |
| `pm-security-submit-overwrite-semantics-2026-11-25` | Fix submit overwrite semantics on person_month_submissions: ON CONFLICT DO UPDATE lets a co-resident overwrite another r | pm-security | medium | open |
| `pm-tech-lead-watch-module-graduation-rule-2026-11-30` | Define watch-module graduation rule (<800 LoC AND characterization tests AND runs_seen resets to 0 for 14d) — ratify or  | pm-tech-lead | high | open |
| `pm-tech-lead-draft-pr-surge-audit-2026-11-30` | Draft-PR surge audit — 11 drafts open, 5 in last 2h; confirm these are legitimate dispatcher auto-opens, not a verdict=c | pm-tech-lead | medium | open |
| `pm-security-shepherd-4010-voice-webhook-rls-release-2026-12-06` | Shepherd PR #4010 (api-handlers voice-webhook RLS no release on error) through merge — security gate: RLS connection mus | pm-security | high | open |
| `pm-security-audit-3794-worker-tenant-context-2026-12-06` | Audit the fire-and-forget tokio::spawn report/automation workers from PR #3794 (tracked by #3996) for tenant-context pro | pm-security | high | open |
| `pm-security-quarantine-burn-rls-penetration-2026-12-06` | Plan the 2 pm-security-owned rows in .github/quarantine/registry.toml (RLS/penetration coverage) burn-down ahead of the  | pm-security | medium | open |
| `pm-scrum-master-decompose-watch-sso-financial-lease-llm-2026-12-06` | Continue Track-1 watch-module decomposition — sso / financial / lease / llm_document, one per PR, behavior-preserving. 2 | pm-scrum-master | medium | open |
| `pm-integration-update-utoipa-voice-oauth-responses-2026-12-08` | Update utoipa responses for /webhooks/voice/oauth/exchange and /refresh (400 OAuthError, 503), then regenerate the TypeS | pm-integration | medium | open |
| `pm-scrum-master-re-check-the-kmp-cloud-runner-blockers-2652-2966-and-decide-whether-to-u-2026-12-09` | Re-check the KMP cloud-runner blockers (#2652, #2966) and decide whether to unblock the 4 mobile-native items | pm-scrum-master | low | open |
| `pm-backend-resume-quarantine-burndown-gated-pg-lane-2026-12-10` | Resume pm-backend release-248 quarantine burn-down: open a PR that moves the first 10-20 'requires Postgres test DB' row | pm-backend | medium | open |
| `pm-scrum-master-rebase-merge-approved-queue-post-cargo-deny-2026-12-11` | Rebase & merge the approved PR queue now that cargo-deny is green on dev (#4013 quarantine burn-down, #4016 worker-super | pm-scrum-master | high | open |
| `pm-scrum-master-resolve-4034-stalled-pr-follow-up-2026-12-11` | Resolve stalled-pr follow-up issue #4034 (PR #3987 sprint-status counter update quarantined by SLA) — reopen with curren | pm-scrum-master | medium | open |
| `pm-qa-dev-base-ci-smoke-after-00252-repair-2026-12-12` | Smoke dev base CI after the 00252 duplicate-migration repair runbook (PR #4052) lands: observe one green run of backend. | pm-qa | high | open |
| `pm-scrum-master-close-out-the-mark-the-two-mobile-native-disposition-action-list-items-d-2026-12-15` | Close out the 'mark the two mobile-native disposition action-list items done' row now that track-3 is formally rescoped- | pm-scrum-master | medium | open |
| `pm-integration-verify-fk-sanitizer-consistency-2026-12-18` | Verify #4161 typed-400 unknown-FK policy is applied consistently across api-server and reality-server error mappings | pm-integration | medium | open |
| `pm-scrum-master-rebase-stalled-migration-prs-2026-12-18` | Rebase/renumber migrations on stalled PRs #4006/#4018/#4019/#4024/#4025/#4028/#4031 + 2 story-2.5 | pm-scrum-master | high | open |
| `pm-scrum-master-split-sso-mod-tests-2026-12-18` | Split oversized sso/mod.rs and sso/tests.rs (9 touches this window) along domain seams | pm-scrum-master | medium | open |
| `code-review-mobile-native-kmp-inquiry-pending-postfilter` | InquiryRepository client-side PENDING filter mismatches paginated page sizes | pm-backend | low | open |
| `code-review-mobile-native-kmp-inquiry-viewings-page-cap` | Inquiry viewings tab silently truncates: hard-coded limit=100, no pagination, client-side filter | pm-backend | low | open |
| `code-review-mobile-native-kmp-apiclient-health-tostring` | ApiClient.healthCheck returns Ktor response.toString() instead of body text | pm-backend | low | open |
| `pm-scrum-master-open-kmp-egress-issue-2026-12-19` | Open a fresh infra issue for the KMP/AGP dl.google.com egress unblock, with an owner and date, so the parked Track 3 mob | pm-scrum-master | low | open |
| `pm-backend-review-4227-board-vote-member-id` | Review #4227 (board vote uses the wrong member id) before it leaves draft; verify voter identity comes from authenticate | pm-backend | high | open |
| `pm-backend-saved-search-worker-lock` | Add pg_advisory_lock or FOR UPDATE SKIP LOCKED around saved-search worker run_once, or enforce single-replica deploy con | pm-backend | medium | open |
| `code-review-mobile-offline-4xx-drop` | mobile offline 4xx drop | pm-backend | low | open |
| `pm-frontend-triage-stacked-ui-prs-3262-3272` | Triage #3262 (budgets wiring) and #3272 (lease and meters UI): both conflict, target non-dev claude/* branches and were  | pm-frontend | low | open |
| `pm-frontend-recheck-partial-screens-coverage` | Re-check the screen refs that coverage.json still marks partial or in-progress (onboarding-tour, accessibility-settings, | pm-frontend | low | open |
| `pm-scrum-master-reconcile-trackers-3215-4217-3104` | Reconcile trackers: close or rewrite #3215; verify #4217 and #3104 against #4235 and #4145 and close if fixed; record SS | pm-scrum-master | medium | open |
| `stalled-review-pr-4215` | stalled review: PR #4215 pm-tech-lead-verify-saved-search-keyset-pagination (8d open, reviewDecision null) | pm-devops | low | open |
| `code-review-reality-web-listinggrid-empty-i18n-retry1` | [DUPLICATE of #2888: already i18n] reality web listinggrid empty i18n [retry 1/2 of failed code-review-reality-web-listi | pm-backend | low | open |
| `code-review-ppt-web-ui-faultlist-no-i18n-retry2` | [STALE: already i18n on dev commit a3a123f73] ppt web ui faultlist no i18n [retry 2/2 of failed code-review-ppt-web-ui-f | pm-tech-lead | low | open |
| `code-review-ppt-web-ui-createdispute-fake-submit-retry1` | [RECONCILED-DROP: already-resolved on dev: fake-submit stub removed 61c7bb18c; real useCreateDispute wired 8faca5cb6] pp | pm-backend | low | open |
| `code-review-ppt-web-ui-disputedetail-i18n-gap-retry1` | [RECONCILED-DROP: already-resolved on dev: disputes screens localized 0c09ee494 (ancestor of base)] ppt web ui disputede | pm-backend | low | open |
| `code-review-ppt-web-ui-error-strings-i18n-retry1` | [STALE: already fixed on dev] ppt web ui error strings i18n [retry 1/2 of failed code-review-ppt-web-ui-error-strings-i1 | pm-backend | low | open |
| `code-review-reality-web-comparison-export-pdf-stub-retry1` | reality web comparison export pdf stub [retry 1/2 of failed code-review-reality-web-comparison-export-pdf-stub] | pm-backend | low | open |
| `code-review-api-core-announcement-roles-legacy-membership` | api core announcement roles legacy membership | pm-backend | low | open |
| `code-review-api-core-fault-report-csv-injection` | api core fault report csv injection | pm-backend | low | open |
| `code-review-api-core-fcm-malformed-token-never-evicted` | api core fcm malformed token never evicted | pm-backend | low | open |
| `code-review-api-core-legacy-notif-push-noop` | api core legacy notif push noop | pm-backend | low | open |
| `code-review-api-core-oauth-refresh-race-drops-revoke-guard` | api core oauth refresh race drops revoke guard | pm-backend | low | open |
| `code-review-api-core-rls-context-deprecated-exported` | api core rls context deprecated exported | pm-security | low | open |
| `code-review-api-core-stmt-import-no-tx` | api core stmt import no tx | pm-backend | low | open |
| `code-review-api-core-syndication-stub-never-called` | api core syndication stub never called | pm-backend | low | open |
| `code-review-api-core-tenant-filter-header-trust` | api core tenant filter header trust | pm-backend | low | open |
| `code-review-api-core-voice-facility-contact-fabricated-success` | api core voice facility contact fabricated success | pm-backend | low | open |
| `code-review-api-core-voice-meter-fake-success` | api core voice meter fake success | pm-backend | low | open |
| `pm-scrum-master-decide-the-api-core-dead-authz-middleware-disposition-delete-vs-wire-1-real-rout` | Decide the api-core dead authz middleware disposition (delete vs wire ≥1 real route behind require_admin / require_authe | pm-scrum-master | medium | open |
| `pm-scrum-master-land-the-named-sso-sso-pm-client-rs-seam-extraction-pkce-exchange-code-for-token` | Land the named SSO sso/pm_client.rs seam extraction (PKCE + exchange_code_for_tokens + get_user_info + introspect_pm_tok | pm-scrum-master | high | open |
| `pm-scrum-master-resume-track-2-quarantine-burn-down-cadence-track-has-not-moved-since-2026-12-20` | Resume Track 2 quarantine burn-down cadence — track has not moved since 2026-12-20 (62/201, 139 pm-backend rows remain,  | pm-scrum-master | high | open |
| `pm-scrum-master-reconcile-stalled-dependabot-cluster-3443-utoipa-swagger-ui-15d-3449-3448-3446-e` | Reconcile stalled dependabot cluster (#3443 utoipa-swagger-ui 15d, #3449/#3448/#3446 expo-* 15d, #4165 github-script 10d | pm-scrum-master | medium | open |
| `pm-scrum-master-act-on-issue-4287-stalled-pr-follow-up-for-the-closed-pr-4215-saved-search-keyse` | Act on issue #4287 (stalled-pr follow-up for the closed PR #4215 saved-search keyset pagination) — the body documents a  | pm-scrum-master | medium | open |
| `pm-data-add-a-one-line-integration-test-that-proves-get-api-v1-agencies-id-and-get-api-v` | Add a one-line integration test that proves `GET /api/v1/agencies/{id}` and `GET /api/v1/agencies/by-slug/{slug}` answer | pm-data | medium | open |
| `pm-data-confirm-reality-server-mark-read-on-view-error-4288-emits-a-tracing-warn-with-in` | Confirm reality-server mark-read-on-view error (#4288) emits a tracing::warn with `inquiry_id` + `user_id` so analytics  | pm-data | low | open |
| `pm-data-open-a-data-quality-follow-up-for-4292-s-llm-max-retries-cap-when-retries-exhaus` | Open a data-quality follow-up for #4292's LLM max_retries cap — when retries exhaust, record the final-attempt failure + | pm-data | low | open |


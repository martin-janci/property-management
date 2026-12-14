# Action list — PPT delivery

<sub>Generated: 2026-12-14T04:05:00Z. Source: `action-list.json`. Schema v2 (`depends_on` normalized per T25 / issue #583).</sub>

**Summary:** 94 total · 45 open · 44 in-progress · 5 done.

## Open

| id | owner | priority | action | dep |
|---|---|---|---|---|
| `pm-devops-unblock-mobile-native-cloud-builds` | pm-devops | high | Unblock mobile-native/KMP builds in the cloud runner (issue #2652) — still 5+ open backlog items structurally unclaim… | none |
| `code-review-mobile-native-kmp-create-listing-not-wired` | pm-backend | medium | KMP realtor CreateListingScreen onSubmit is a NotImplementedError stub — form data discarded | none |
| `code-review-mobile-native-kmp-inquiries-response-contract` | pm-backend | medium | mobile-native-kmp InquiriesResponse required page_size mismatches reality-server `limit` — MissingFieldException on e… | none |
| `code-review-mobile-native-kmp-http-client-no-timeout` | pm-backend | low | Shared Ktor HttpClient has no HttpTimeout - mobile API calls can hang indefinitely | none |
| `code-review-mobile-native-kmp-my-listings-pagination-cap` | pm-backend | low | Reality mobile MyListings + portfolio analytics silently cap at 100 listings (no pagination) | none |
| `code-review-mobile-native-kmp-sso-error-body-unguarded` | pm-backend | low | KMP realtor SSO error-body parsing is unguarded — crashes on non-JSON response | none |
| `pm-qa-confirm-non-kmp-medium-confidence-2026-11-09` | pm-qa | medium | QA audit: non-mobile-native backlog items with confidence=medium need a one-shot verification step before Phase 3 can… | none |
| `pm-scrum-master-cloud-runner-kmp-swagger-ui-egress-unblock-2026-11-16` | pm-scrum-master | high | Unblock mobile-native/KMP and swagger-ui egress in the cloud runner (#2652, #2966). Claimable work is a small share o… | none |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-in-the-cloud-runner-2652-2-2026-11-20` | pm-scrum-master | high | Unblock KMP and swagger-ui egress in the cloud runner (#2652, #2966) | none |
| `pm-backend-address-mobile-native-stubs-2026-11-21` | pm-backend | medium | Address mobile-native stubs: CreateListingScreen onSubmit NotImplementedError + InquiriesResponse page_size/limit con… | none |
| `pm-scrum-master-unblock-kmp-swagger-ui-egress-2652-2966-2026-11-21` | pm-scrum-master | high | Unblock KMP + swagger-ui egress in the cloud runner (#2652, #2966) — claimable still ≈9/72 | none |
| `pm-scrum-master-unblock-mobile-native-kmp-swagger-ui-egress-in-the-cloud-run-2026-11-22` | pm-scrum-master | high | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structur… | none |
| `pm-scrum-master-unblock-kmp-and-swagger-ui-egress-2652-2966-2026-11-24` | pm-devops | high | Unblock mobile-native/KMP + swagger-ui egress in the cloud runner (#2652, #2966) — 4 KMP backlog items still structur… | none |
| `pm-security-submit-overwrite-semantics-2026-11-25` | pm-security | medium | Fix submit overwrite semantics on person_month_submissions: ON CONFLICT DO UPDATE lets a co-resident overwrite anothe… | pm-product |
| `pm-tech-lead-watch-module-graduation-rule-2026-11-30` | pm-tech-lead | high | Define watch-module graduation rule (<800 LoC AND characterization tests AND runs_seen resets to 0 for 14d) — ratify … | pm-scrum-master |
| `pm-tech-lead-draft-pr-surge-audit-2026-11-30` | pm-tech-lead | medium | Draft-PR surge audit — 11 drafts open, 5 in last 2h; confirm these are legitimate dispatcher auto-opens, not a verdic… | dispatcher owner |
| `pm-scrum-master-dedupe-action-list-kmp-variants-2026-11-30` | pm-scrum-master | medium | Dedupe action-list rows for KMP cloud-runner unblock — 5 pm-scrum-master-* variants saturate top-5 priority slots; co… | none |
| `pm-scrum-master-unblock-kmp-cloud-builds-2652-2966-or-declare-the-mobile-nat` | pm-scrum-master | medium | Unblock KMP cloud builds (#2652, #2966) or declare the mobile-native track out of cloud scope for this sprint | none |
| `pm-qa-worker-supervision-contract-test-2026-12-04` | pm-qa | high | Author a worker-supervision contract test template for background tasks (panic surfaces as log + metric + optional re… | none |
| `pm-security-shepherd-4010-voice-webhook-rls-release-2026-12-06` | pm-security | high | Shepherd PR #4010 (api-handlers voice-webhook RLS no release on error) through merge — security gate: RLS connection … | pm-qa |
| `pm-security-audit-3794-worker-tenant-context-2026-12-06` | pm-security | high | Audit the fire-and-forget tokio::spawn report/automation workers from PR #3794 (tracked by #3996) for tenant-context … | pm-scrum-master |
| `pm-security-quarantine-burn-rls-penetration-2026-12-06` | pm-security | medium | Plan the 2 pm-security-owned rows in .github/quarantine/registry.toml (RLS/penetration coverage) burn-down ahead of t… | pm-qa |
| `pm-scrum-master-decompose-watch-sso-financial-lease-llm-2026-12-06` | pm-scrum-master | medium | Continue Track-1 watch-module decomposition — sso / financial / lease / llm_document, one per PR, behavior-preserving… | pm-backend |
| `pm-integration-update-utoipa-voice-oauth-responses-2026-12-08` | pm-integration | medium | Update utoipa responses for /webhooks/voice/oauth/exchange and /refresh (400 OAuthError, 503), then regenerate the Ty… | gh-issue-4026 |
| `pm-scrum-master-re-check-the-kmp-cloud-runner-blockers-2652-2966-and-decide-whether-to-u-2026-12-09` | pm-scrum-master | low | Re-check the KMP cloud-runner blockers (#2652, #2966) and decide whether to unblock the 4 mobile-native items | none |
| `pm-backend-resume-quarantine-burndown-gated-pg-lane-2026-12-10` | pm-backend | medium | Resume pm-backend release-248 quarantine burn-down: open a PR that moves the first 10-20 'requires Postgres test DB' … | pm-backend-shepherd-4031-canonical-cargo-deny-fix-2026-12-10 |
| `pm-scrum-master-rebase-merge-approved-queue-post-cargo-deny-2026-12-11` | pm-scrum-master | high | Rebase & merge the approved PR queue now that cargo-deny is green on dev (#4013 quarantine burn-down, #4016 worker-su… | pm-backend |
| `pm-scrum-master-resolve-4034-stalled-pr-follow-up-2026-12-11` | pm-scrum-master | medium | Resolve stalled-pr follow-up issue #4034 (PR #3987 sprint-status counter update quarantined by SLA) — reopen with cur… | pm-backend |
| `pm-qa-dev-base-ci-smoke-after-00252-repair-2026-12-12` | pm-qa | high | Smoke dev base CI after the 00252 duplicate-migration repair runbook (PR #4052) lands: observe one green run of backe… | pm-backend 00252 migration repair runbook (#4052) merged |
| `code-review-ppt-web-ui-moderation-full-reload-nav-retry1` | pm-tech-lead | low | ppt web ui moderation full reload nav [retry 1/2 of failed code-review-ppt-web-ui-moderation-full-reload-nav] | None |
| `code-review-api-core-stmt-upload-no-tx-retry1` | pm-backend | low | api core stmt upload no tx [retry 1/2 of failed code-review-api-core-stmt-upload-no-tx] | None |
| `code-review-api-core-syndication-worker-missing-retry1` | pm-backend | low | api core syndication worker missing [retry 1/2 of failed code-review-api-core-syndication-worker-missing] | None |
| `code-review-mobile-rn-widgetsettings-i18n-retry1` | pm-backend | low | mobile rn widgetsettings i18n [retry 1/2 of failed code-review-mobile-rn-widgetsettings-i18n] | None |
| `pm-scrum-master-shepherd-the-second-domain-seam-carve-on-routes-sso-rs-sso-callback-pe-2026-12-14` | pm-scrum-master | high | Shepherd the second domain-seam carve on routes/sso.rs (SSO callback persistence or session eviction) now that roles.… | none |
| `pm-scrum-master-dispatch-the-dependabot-pair-4116-cargo-minor-patch-4110-npm-minor-pat-2026-12-14` | pm-scrum-master | high | Dispatch the dependabot pair #4116 (cargo-minor-patch) + #4110 (npm-minor-patch, remaining) through the 2-min auto-ap… | none |
| `pm-scrum-master-open-a-sprint-status-reconciliation-note-recording-the-quarantine-regi-2026-12-14` | pm-scrum-master | high | Open a sprint-status reconciliation note recording the quarantine registry drift (cadence.md example still prints tot… | none |
| `pm-scrum-master-mark-the-two-mobile-native-disposition-action-list-items-done-track-3-2026-12-14` | pm-scrum-master | medium | Mark the two mobile-native disposition action-list items done (track-3 rescope-out was formalized 2026-12-12 via deci… | none |
| `pm-scrum-master-watch-open-pr-aging-nothing-older-than-3-days-in-the-dependabot-pair-k-2026-12-14` | pm-scrum-master | medium | Watch open-PR aging — nothing older than 3 days in the dependabot pair; keep churn-driven refactor cadence (doc core.… | none |
| `pm-scrum-master-fold-the-sso-tests-rs-multi-touch-pattern-into-track-1-notes-as-a-test-2026-12-14` | pm-scrum-master | low | Fold the sso/tests.rs multi-touch pattern into Track-1 notes as a 'test-deduplication seam' sub-pattern — one note, n… | none |
| `pm-devops-reconcile-quarantine-registry-drift-run-python3-github-workflows-scrip-2026-12-14` | pm-devops | high | Reconcile quarantine registry drift — run `python3 .github/workflows/scripts/check-quarantine-age.py --summary` and u… | none |
| `pm-devops-dispatch-the-dependabot-pair-4116-cargo-minor-patch-4110-npm-minor-pat-2026-12-14` | pm-devops | high | Dispatch the dependabot pair #4116 (cargo-minor-patch) + #4110 (npm-minor-patch) — verify required CI contexts are gr… | none |
| `pm-devops-cron-the-quarantine-cadence-summary-check-quarantine-age-py-summary-we-2026-12-14` | pm-devops | medium | Cron the quarantine-cadence summary (`check-quarantine-age.py --summary`) weekly on Monday 02:00 UTC, posting the gre… | none |
| `pm-devops-open-a-fresh-cloud-runner-kmp-egress-tracking-issue-per-the-track3-mob-2026-12-14` | pm-devops | medium | Open a fresh cloud-runner KMP egress tracking issue per the track3-mobile-native-rescope-out.md re-entry trigger (old… | none |
| `pm-devops-monitor-research-land-yml-for-silent-drop-carry-the-7-consecutive-day-2026-12-14` | pm-devops | low | Monitor research-land.yml for silent-drop — carry the 7-consecutive-day no-missed-day gate; rotate alert to Telegram … | none |
| `pm-devops-review-the-churn-signal-on-backend-servers-reality-server-src-routes-s-2026-12-14` | pm-devops | low | Review the churn signal on backend/servers/reality-server/src/routes/sso/tests.rs (2 merges this cycle, #4103 + #4104… | none |

## In-progress (last 20)

| id | owner | priority | action |
|---|---|---|---|
| `pm-data-hardening-burndown-series-2026-11-28` | pm-devops | high | Add a machine-readable Hardening burn-down series (date, workstream, rows_total, rows_deleted, rows_converted_to_gate… |
| `pm-scrum-master-3612-supersede-check-2026-11-19-retry1` | pm-scrum-master | high | Decide fate of #3612 (paginate agency import history): #3610 fixed total; confirm if #3612 still adds page/offset or … |
| `pm-scrum-master-listings-rs-merge-sequence-2026-11-19-retry1` | pm-scrum-master | high | Sequence listings.rs PRs: rebase #3617 (record_view existence + per-IP throttle) and #3628 (suggestions region seed);… |
| `pm-scrum-master-sweep-postsplit-modules-rls-before-verify-2026-11-21-retry1` | pm-scrum-master | high | Sweep the new push/ and voice_webhooks/ child modules for the RLS-before-verify ordering bug that survived the split … |
| `pm-integration-notification-retention-contract-2026-11-29` | pm-integration | low | Verify #3911 nil-id notification-group retention + cohort metric — check for wire-contract changes or backfill needs |
| `gh-issue-3941` | pm-tech-lead | medium | stalled-pr: code-review-mobile-rn-helpcenter-content-hardcoded-english (approved PR #3916 — non-mechanical conflict) … |
| `code-review-ppt-web-ui-community-wired-nonfunctional-retry1` | pm-backend | medium | ppt web ui community wired nonfunctional [retry 1/2 of failed code-review-ppt-web-ui-community-wired-nonfunctional] |
| `pm-frontend-promote-drafts-3714-ppt-web-date-number-locale-formatters-an-2026-11-22-retry1` | pm-frontend | high | Promote drafts #3714 (ppt-web date/number locale formatters) and #3715 (ppt-web native confirm dialogs) to ready-for-… |
| `pm-scrum-master-promote-or-close-the-5-draft-prs-3713-dispatcher-dev-truth-g-2026-11-22-retry1` | pm-scrum-master | medium | Promote-or-close the 5 draft PRs (#3713 dispatcher dev-truth guard, #3714 ppt-web date/number locale, #3715 ppt-web n… |
| `pm-scrum-master-triage-new-issue-3711-dispatcher-signals-promote-dev-truth-g-2026-11-22-retry1` | pm-scrum-master | medium | Triage new issue #3711 (dispatcher signals-promote dev-truth guard follow-up) into the dispatcher-reliability track [… |
| `code-review-reality-server-import-jobs-total-pagelen` | pm-backend | low | reality server import jobs total pagelen |
| `pm-backend-add-a-regression-test-for-3975-covering-the-scheduler-s-skip` | pm-backend | high | Add a regression test for #3975, covering the scheduler's Skip missed-tick behavior in build_ticker (backend/servers/… |
| `gh-issue-4026` | pm-security | high | ci: cargo-deny red on all backend PRs — serde_json advisories + yanked pin-project-lite (blocks merge pipeline) (Clos… |
| `gh-issue-4033` | pm-tech-lead | medium | Follow-up: QR scan contact & building_access payloads have no wired consumer — silent no-op (PR #3957) (Closes #4033) |
| `pm-backend-add-ci-guard-duplicate-migration-prefix-2026-12-10` | pm-devops | high | Add a backend.yml early-stage CI guard that fails the workflow when two files under backend/crates/db/migrations/ sha… |
| `pm-qa-backfill-p1-regression-tests-from-3985-map-2026-12-12` | pm-qa | high | Back-fill the 35 untested P1 regression tests catalogued in docs/validation/fix-to-test-map-pr-3985.md (insurance aut… |
| `pm-qa-launch-w1-quarantine-burndown-batch-2026-12-12` | pm-qa | high | Launch W1 of the 2026-12-04 quarantine weekly slice plan (docs/process/triage/2026-12-04-quarantine-burndown-slice-pl… |
| `stalled-review-pr-3830` | pm-tech-lead | low | Stalled review: PR #3830 chore(deps) gradle-minor-patch bump (8d, no reviewDecision) |
| `stalled-review-pr-3987` | pm-tech-lead | low | PR #3987 (sprint-status counters update) stalled 8d, bot-comment only |
| `pm-scrum-master-merge-dispatcher-drafts-3891-3893-2026-11-28-retry1` | pm-security | high | Review and merge dispatcher drafts #3891, #3892 and #3893 (listings.rs db-error leak first) [retry 1/2 of failed pm-s… |

## Recently closed (this run)

- `stalled-review-pr-3831` — merged via PR #4113 (sqlx 0.9.1 re-land)
- `stalled-review-pr-3832` — merged via PR #4114 (cargo-minor-patch group re-land)
- `stalled-review-pr-3945` — merged via PR #4109 (npm-minor-patch partial re-land)
- `pm-devops-mobile-native-disposition-decide-2026-12-05` — resolved via rescope-out decision 2026-12-12 (docs/runbooks/decisions/track3-mobile-native-rescope-out.md) + PR #4100 shepherd note
- `pm-tech-lead-re-evaluate-track-3-mobile-native-blocked-on-2652-2966-and-the-parked-nf-2026-12-09` — resolved via rescope-out decision 2026-12-12 + PR #4100 shepherd note

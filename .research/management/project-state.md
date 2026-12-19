# Project State — 2026-12-19

<sub>Last regenerated: 2026-12-19T04:19:00Z by routine · role focus today: pm-tech-lead, pm-scrum-master</sub>

## Exec summary

Delivery sprint (Epics 6/7A/8A/10A/10B/80) closed 2026-11-21. Active sprint is the Hardening & Refactor track: modules-under-watch (2/6) and the pm-backend quarantine burn-down (147 rows, due 2027-02-19). All 49 stories in `coverage.json` are done, so planning falls back to hardening items. Today's slice shipped 23 PRs across SSO hardening, reality-web i18n/error-handling fixes, two uncovered DB-error-propagation fixes, and one saved-search pagination data-loss fix.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 7/7 done (coverage scope)

## Shipped since last run

- 23 PRs merged on dev (#4179–#4202)
- #4179 reality-server SSO open-redirect guard extracted
- #4180 test-secret pollution fix (unblocks api-server verify suite_4; closes #4168)
- #4181 UC-51 realtor hub count scoped to active listings
- #4182 SSO failure-mode matrix docs
- #4183 /logout `LOGOUT_FAILED` TypeSpec
- #4184 reality-web SSO callback nonce handling (one-shot CSRF consumed on provider error)
- #4185 reality-web CSV import mutation error surfacing
- #4186 reality-web account edit locale strings
- #4187 sso/sessions.rs tie-at-threshold invariant
- #4188 favorites `/ids` N+1 photo subquery fix
- #4190 reality-web for-agents i18n
- #4191 agency inquiries i18n locale-parity guard
- #4192 SSO no-leak body assertion helper
- #4193 paginate portfolio-analytics `/properties/metrics` + `total_count`
- #4194 fix(api-server) platform-admin support user detail DB-error propagation (no test)
- #4195 fix(api-server) Booking.com reservation sync DB-error propagation (no test)
- #4196 ppt-web-core stop trusting unverified JWT role claim for UI role gating
- #4197 EDD record card i18n (`aml.edd.card.*`)
- #4198 api-handlers resolve per-request AI/tenant config env reads into boot-time AppState
- #4199 facilities swallowed facility-lookup error logged
- #4200 PortfolioListPage wired to the portfolios API (was mock data)
- #4201 validate moderation API enums instead of unchecked casts
- #4202 reality-server paginate saved-search alert matching (data-loss fix)

## What's next — top 5

1. **[high]** Verify `(published_at, id)` tuple cursor + `match_limit+1` same-timestamp test in `saved_search_alerts.rs::find_new_matches` / `enqueue_and_advance_saved_search_to` — owner: pm-backend (dep: pm-tech-lead ADR).
2. **[high]** Supervise 4 remaining background loops (`scheduler_tick`, `push_fanout`, `quiet_hours_drain`, `notification_digest`) via `services::spawn_background_worker` + panic-restart tests; close #4189 — owner: pm-backend.
3. **[high]** Add regression tests for #4194 + #4195 DB-error propagation fixes, and sweep for other swallowed `sqlx::Error` sites — owner: pm-backend.
4. **[high]** Reconcile sprint-status counters against the live quarantine registry (147 rows, 54/201 burned), record #4180 against the modules-under-watch workstream — owner: pm-backend.
5. **[medium]** Review and land draft code-review PRs #4203-#4206 (mobile-rn i18n, ppt-web-ui compliance prompt, File Dispute discard) — owner: pm-frontend.

## Blockers

- Track 3 mobile-native backlog (4 items, rescoped-out) — KMP/AGP `dl.google.com` egress blocked in the cloud runner; no open issue/owner. **Mitigation:** pm-devops to open a fresh tracking issue with owner + date; re-entry trigger from the decision note is referenced.

## Role focus today

- **pm-tech-lead:** `saved_search_alerts.rs` keyset + watermark semantics; worker supervision rollout; sso/mod.rs decomposition seam; churn-hotspot triage for PortfolioListPage.tsx + for-agents.
- **pm-scrum-master:** reconcile sprint-status with 23 merged PRs; quarantine burn-down cadence; #4189 triage; draft PR #4203-#4206 landing SLA.

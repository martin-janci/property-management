# Decision log — PPT delivery

> Maintained by `pm-scrum-master`. Append decisions; never delete. Format below.

## Decisions made

### DEC-001 — Epic 2B build order: land infra first, formally defer dependent slices

**Date:** 2026-05-24
**Owner:** pm-tech-lead
**Status:** decided

**Decision:**
Land Epic 2B notification infrastructure (event bus, WebSocket server, push/FCM/APNs, email dispatch) **before** picking up:
- Epic 6 stories 6.2+ (announcement viewing/comments/pinning that trigger notifications on publish)
- Epic 8A.2 notification dispatch logic
- Epic 8A.3 WebSocket-based preference sync

The formally deferred slices are:
- `6-2-announcement-viewing-acknowledgment`
- `6-3-announcement-comments-discussion`
- `6-4-pinned-announcements`
- `6-5-direct-messaging` (requires WS realtime)
- `8a-2-critical-notification-override` (dispatch half)
- `8a-3-notification-preference-sync` (WS half)

**Rationale:**
1. **Zero WS infrastructure exists.** No WebSocket server (Axum upgrade handler, connection registry, pub/sub bridge) exists in `backend/`. Only type definitions and notification preference models are present. Building 8A.3 or 6-5 real-time features now means writing throw-away stubs that will be replaced when 2B lands — a confirmed high-probability, high-impact rework risk (risks.json `pm-tech-lead-notification-ws-foundation-rework`).
2. **Sprint notes already acknowledge the deferrals.** `sprint-status.yaml` explicitly records "Story 8A.2 notification dispatch logic deferred — requires Epic 2B" and "Story 8A.3 WebSocket sync deferred — requires WebSocket infrastructure". This decision formalises what the sprint already implies.
3. **Feature-flag alternative is not cost-free.** Freezing dependent slices behind feature flags requires flag infrastructure that doesn't exist either. Landing 2B directly is cleaner and lower net effort than building a flag system first.
4. **No functional regression.** The deferred stories have no shipped frontend yet (all `apiStatus: stub` or `ready-for-dev`). Deferring them does not break anything currently live.
5. **2B unblocks multiple epics at once.** Once 2B lands it unblocks 8A.2, 8A.3, 6-2 through 6-5, and the future direct-messaging realtime slice — making it the highest-leverage infrastructure investment in the current backlog.

**Scope of Epic 2B to land (in order):**
1. Story 2B.1 — Event Bus Foundation (Redis pub/sub adapter in `backend/crates/`)
2. Story 2B.2 — Push Notification Service (FCM/APNs via HTTP v1)
3. Story 2B.3 — Email Notification Service (dispatch, not preference toggle — `services/email.rs` skeleton exists)
4. Story 2B.4 — In-App Notification Center (DB-backed, REST endpoints for list/mark-read)
5. Story 2B-C.1 — WebSocket Real-Time Sync (Axum WS upgrade handler, ADR-008)

Stories 2B.5 (Privacy-Aware Design), 2B.6 (Offline Sync Queue), 2B.7 (Idempotency), and 2B-C.2/2B-C.3 can follow in a subsequent sprint as they do not block the immediate Epic 6/8A unblock.

**Formally deferred (not deleted from backlog):**
The stories listed in "deferred slices" above remain in the backlog at their current priority. They are unblocked the moment Epic 2B stories 1–5 (including WS) are merged to dev. pm-scrum-master should re-sequence them into the sprint immediately after 2B lands.

**Unblock trigger table (pm-scrum-master, 2026-05-24):**

| Epic 2B story merged | Unblocks |
|---|---|
| `2b-1-event-bus-foundation` | 8a-2 dispatch half (can begin wiring event emission) |
| `2b-2-push-notification-service` | push leg of 6-2/6-3/6-4 notification dispatch |
| `2b-3-email-notification-service` | email leg of 6-2/6-3/6-4 notification dispatch |
| `2b-4-in-app-notification-center` | in-app notification display on 6-2/6-3/6-4 views |
| `2b-c1-websocket-realtime-sync` | 8a-3 WS half, 6-5 direct messaging realtime, future DM slice |
| All five (2b-1 → 2b-c1) merged | Full re-sequencing: 6-2/6-3/6-4/6-5/8a-2-dispatch/8a-3 move to ready-for-dev |

**Sprint sequencing note (pm-scrum-master, 2026-05-24):**
DEC-001 is the authoritative sequencing record. `sprint-status.yaml` updated to reflect:
Epic 2B stories (`2b-1 → 2b-2 → 2b-3 → 2b-4 → 2b-c1`) are sequenced first;
stories 6.2–6.5, 8A.2 dispatch, and 8A.3 WS sync are formally marked `blocked`
until those five stories merge to `dev`. pm-scrum-master will re-sequence them
into the sprint immediately after 2B lands, using the unblock trigger table above.

**DEC-001 unblock-trigger status (2026-05-25, pm-scrum-master):**
All five sequenced Epic 2B stories have effectively landed — **PR #463 (notification pipeline: event bus + push/email/in-app transports) and PR #472 (WebSocket realtime sync) merged 2026-05-25**. The unblock triggers in the table above have **fired**: 6-2/6-3/6-4/6-5, 8A.2 dispatch half, and 8A.3 WS half are unblocked. 6-5 (direct messaging) and the WS leg of 8a-3 are now delivered; the Epic 6 announcement web UI (6-2/6-3/6-4) moved to ready-for-dev and is in flight as draft PRs #474/#475/#479. Remaining: 8a-3 mobile-push leg (FCM/APNs).

---

## Decisions needed
- ~~Whether to pull Epic 2B notification infrastructure into the current sprint to unblock Epic 6 publish + 8A.2 dispatch — owner: pm-scrum-master _(raised 2026-05-23)_~~ **RESOLVED by DEC-001 (PR #442) + sprint-status sequencing (2026-05-24); unblock triggers FIRED 2026-05-25 (PRs #463/#472)**
- ~~Merge target/priority for security PR #435 vs. feature review backlog — owner: pm-tech-lead _(raised 2026-05-23)_~~ **RESOLVED — #435 merged; residual findings (#438/#439) reduced (SSRF #450 + ProtectedRoute #459 landed); remaining items owned by pm-security**
- ~~Whether to delete the dead AuthHandler/BuildingHandler modules now vs. wire them as the canonical path — owner: pm-tech-lead _(raised 2026-05-23)_~~ **RESOLVED — PR #437 deleted these modules**
- **NEW (2026-05-25, pm-frontend):** Should the Epic 6 announcement web UI ship as one squashed PR or land incrementally via #474 → #475 → #479? The three drafts share `AnnouncementsPage` and risk merge conflicts if landed out of order — owner: pm-frontend / pm-scrum-master.
- **NEW (2026-05-25, pm-qa):** Adopt a PR-merge policy requiring a test file for every security-labelled fix? PR #493 (equipment IDOR) included a regression test; PR #497 (inquiry IDOR) shipped without one — owner: pm-tech-lead.
- **NEW (2026-05-25, pm-qa):** P0-this-sprint vs formal deferral for high-severity #480 (JWT in WS access logs) and #481 (OAuth refresh-token revocation bypass) before 8a-3 / 10a-1 / 10a-3 are promoted to done — owner: pm-security + pm-tech-lead.
- **NEW (2026-05-25, pm-scrum-master):** Merge sequence for App.tsx route changes (80-3 mediation wiring first, then #503 system announcements) to prevent triple-conflict rebases on the top churn hotspot — owner: pm-frontend.
- **NEW (2026-05-27, pm-security):** Treat #614 (`update_schedule` missing RBAC), #624 (`update_schedule` missing tenant/org scope), and #617 (cookie `Path` breaking change from PR #565) as pre-release P0/P1 blockers gating Epic 81 promotion — owner: pm-security. _(#617 cookie-Path leg RESOLVED 2026-05-28 by PR #642 — auth.rs+sso.rs reconciliation with tests; #614/#624 still open.)_
- **NEW (2026-05-28, pm-data):** Should support-staff reads through the new Support Data admin page (#635) emit their own audit/analytics events (who viewed which tenant's diagnostics, who revoked sessions), separate from the `audit_read` capability gate, and should the FaultStatusCount metric be unified with the owner/portfolio fault KPIs into one shared definition? — owner: pm-data / pm-backend.
- **NEW (2026-05-29, pm-integration):** Accept or defer the sqlx 0.8→0.9 upgrade (Dependabot PR #666) this sprint — a workspace-wide DB-layer major bump that may break `query!`/`migrate`; needs a go/no-go with a named backend owner and a `cargo check --workspace` pass before landing — owner: pm-backend / pm-tech-lead.
- **NEW (2026-05-29, pm-integration):** Canonical fix for Airbnb at-least-once duplicate `SYNC_EXTERNAL` jobs (`bug-webhook-airbnb-dup-sync-jobs`): DB event_id dedup table (ON CONFLICT DO NOTHING) vs worker-level idempotent upsert — owner: pm-backend.
- **NEW (2026-05-29, pm-integration):** Must the Redis push-fanout BLPOP drain (`dx-push-fanout-blpop-drain`) ship before Epic 8A is considered production-shippable? sprint-status marks 8A done but the fanout path is a logging no-op — owner: pm-product / pm-backend.
- **NEW (2026-06-15, pm-qa):** Pre-push fmt/clippy gate (#1375) — local hook only, CI status check, or both? Owner: pm-tech-lead.
- **NEW (2026-06-15, pm-qa):** Triage protocol for the 18 follow-up issues #1360-#1377 — bulk-assign by theme to per-role queues, or per-issue triage? Owner: pm-scrum-master.
- **NEW (2026-06-15, pm-qa):** Promotion-gate policy — should each high-severity coverage gap (atomicity, IDOR, RLS) block its source epic's done-promotion until a failing-on-main test exists? Owner: pm-tech-lead + pm-qa.
- **NEW (2026-06-16, pm-devops):** Scope of pre-push fmt/clippy gate (#1431): local hook only, CI status check, or both? Local-only did NOT catch the #1426 → #1437 compile break. Owner: pm-tech-lead.
- **NEW (2026-06-16, pm-devops):** `dev`-push smoke gate enforcement model — fail-fast (block the push) vs warn-only (notify but allow)? backend.yml currently runs on PR only; #1437 would have been caught by an on-push `cargo check --workspace --tests`. Owner: pm-tech-lead + pm-devops.
- **NEW (2026-06-16, pm-devops):** CI bisect protocol when `dev` breaks — who owns + escalates? PR #1426 → #1437 was not surfaced for ~1 day. Owner: pm-scrum-master.

---

## Decisions logged 2026-07-23 (Phase 1.6 — pm-scrum-master + pm-data)

- **NEW (2026-07-23, pm-scrum-master):** Prioritize the 2 remaining `partial` MVP stories (84-1 direct-to-S3 upload wiring, 84-2 document-sign page) over post-merge follow-up issues in the next implementer window — both are frontend-only, backend is shipped, and closing them would take the project to 49/49. Owner: pm-frontend.
- **NEW (2026-07-23, pm-scrum-master):** Cross-cutting webhook hardening audit — treat #2485 (layout webhook lacks timestamp/replay guard) as a symptom, not an isolated bug. Booking / Airbnb / esignature / layout webhooks need parity check for signature verification, timestamp window, and replay protection. Owner: pm-integration + pm-security.
- **NEW (2026-07-23, pm-data):** Minimum-analytics DoD for new stories — proposed. Every new story that ships user-facing behavior must define at least (a) a business event, (b) an audit event if it mutates cross-tenant or platform-admin state, and (c) a KPI dashboard link (even if placeholder). Owner: pm-scrum-master + pm-data to decide binding vs advisory.
- **NEW (2026-07-23, pm-data):** Layout & Content Manager pilot shipped with zero instrumentation — publish/webhook analytics event schema needs to be defined before adoption grows and retrofitting becomes costly. Sequenced as `data-layout-publish-event-tracking-2026-07-23` on action-list. Owner: pm-data + pm-backend.
- **NEW (2026-07-23, pm-data):** Retention policy for `support_tooling_events` — carried over from 2026-05-28 open decision, still unresolved. Publishing a policy (TTL vs indefinite, PII classification) is now blocking pm-data's ability to expand the audit event pattern to disputes/OAuth/layout. Owner: pm-security + pm-data.
- **NEW (2026-07-23, pm-data):** FaultStatusCount metric unification — also carried over from 2026-05-28. As dashboards expand, dual definitions will produce contradictory numbers. Owner: pm-data (final call).

---

## Decisions logged 2026-07-30 (Phase 1.6 — pm-scrum-master + pm-backend)

- **NEW (2026-07-30, pm-scrum-master):** Reviewer-slot policy for large-scope feature PRs — the accounting MVP-loop trio (#2555 / #2558 / #2559) has been draft-ready for 2 days with no reviewer engagement, showing the dispatcher stack is now bottlenecked on reviewer capacity, not implementer capacity. Owner: pm-tech-lead to define whether large-scope PRs get an explicit reviewer slot or if reviewer rotation is added to the daily routine.
- **NEW (2026-07-30, pm-backend):** Standard: a hotfix that ships without a regression test needs an explicit follow-up issue at merge time (not discovered a run later). The PR #2547 (scheduler retention prune) and PR #2568 (Android SSO CSRF, half-wired) both slipped through this hole in the last two windows. Owner: pm-tech-lead.

---

## Decisions logged 2026-08-25 (Phase 1.6 — pm-scrum-master + pm-qa)

- **NEW (2026-08-25, pm-scrum-master):** Explicit implementer-pair window for 84-1 + 84-2 — both partial MVP stories are frontend-only on shipped APIs and have not moved for 3 upkeep windows (2026-07-30 / 08-06 / 08-25). Consider promoting from the ranked backlog directly rather than waiting for the dispatcher to spawn them individually. Owner: pm-frontend / pm-scrum-master.
- **NEW (2026-08-25, pm-qa):** Dispatcher-spawned fix PRs should require a failing-on-main regression test file in the same PR before entering the merge queue (enforced via CI diff-guard). The auto-review loop closed 7/7 in-window this run, but 5 of the 7 shipped without a regression test — the loop's compensating-transaction property masks a growing test-shadow debt. Owner: pm-tech-lead + pm-qa.
- **NEW (2026-08-25, pm-qa):** Adopt eslint-plugin-react-hooks + i18next/no-literal-string in `frontend/apps/mobile` — 3 of this window's mobile-rn PRs (#2835 conditional hooks / #2836 hardcoded en / #2837 hardcoded en) fixed defects a static lint would catch. Blocking-on-first-adoption vs warn-only-for-one-sprint is the open question. Owner: pm-frontend + pm-qa.
- **NEW (2026-08-25, pm-qa):** Shared proptest fuzz-corpus discipline for sanitizers (CSV, XSS, HTML, JSON) — PR #2827 closed one CSV bypass but the sanitizer test suite is per-input, not corpus-driven; a shared corpus crate under `backend/crates/` would prevent the next class-of-bug from being fixed one-input-at-a-time. Owner: pm-tech-lead.

---

## Decisions logged 2026-10-28 (Phase 1.6 — pm-scrum-master + pm-frontend)

- **NEW (2026-10-28, pm-frontend):** eslint-plugin-react-hooks + i18next/no-literal-string in `frontend/apps/mobile` — carried from 2026-08-25, now 64 days unresolved; the exact defects it predicts keep landing (VoteDetail dead i18n fallback, ranked ballot). Proposal: enable both, warn-only for one sprint, blocking from the next. Owner: pm-frontend + pm-qa.
- **NEW (2026-10-28, pm-frontend):** Per-form MSW/Mirage e2e-smoke gate before merge — three "wire-the-button-but-not-the-POST" bugs (ReportFault, reality-web /sell, VoteDetail ranked) in 7 days. Scope question: every form Submit-handler, or only critical paths (fault reporting, selling, voting)? Owner: pm-qa + pm-tech-lead.
- **NEW (2026-10-28, pm-scrum-master):** Staleness-bias in `pm_cursor` rotation — pm-frontend came up 83 days stale while 12 UI findings accumulated. Proposal: if any pm-* role is >60 days stale, prefer it over the current rotation index on the next run. Owner: pm-scrum-master.

---

## Decisions logged 2026-11-09 (Phase 1.6 — pm-scrum-master + pm-qa)

- **NEW (2026-11-09, pm-scrum-master):** Prioritize non-mobile-native Phase 1.5 segment selection this run to refill the collapsed planner buffer (6/72 claimable). Churn-alignment can be overridden when buffer-low fires. Owner: pm-scrum-master.
- **NEW (2026-11-09, pm-scrum-master):** Promote-with-confidence-upgrade for `code-review-ppt-web-core-refresh-token-localstorage` — the only non-mobile-native open row today has confidence=medium which blocks the security fast-track. Either open the diff and upgrade to high, or drop. Owner: pm-security.
- **NEW (2026-11-09, pm-qa):** Carried from 2026-08-25 — adopt eslint-plugin-react-hooks + i18next/no-literal-string in frontend/apps/mobile, 76 days unresolved. The exact defect class keeps shipping (registry hardcoded strings landed this window, caught only by post-merge review). Owner: pm-frontend + pm-qa.
- **NEW (2026-11-09, pm-qa):** Add a dispatcher-self-test.sh regression that covers quarantined-row recovery so #3357-class stalls fail CI instead of silently queueing for weeks. Owner: pm-devops + pm-qa.
- 2026-11-13: Lag-floor policy for the daily research routine — hard-fail at >48h lag? Owner: pm-devops.
- 2026-11-13: Dependabot major-review SLA — WIP cap + 72h review window for majors. Owner: pm-devops.
- 2026-11-13: #3357 dispatcher-stall operator action — likely self-resolved by the 58-PR burst. Owner: pm-scrum-master.

---

## Decisions logged 2026-11-17 (Phase 1.6 — pm-scrum-master + pm-data)

- **NEW (2026-11-17, pm-scrum-master):** Bundle the three digest findings (INNER-JOIN cohort drop, no `abandoned_at` terminal state, advisory-lock release leak) into one plan/PR with a single design review, or ship them separately? A single bundle reduces churn on the two hotspot files. Owner: pm-tech-lead.
- **NEW (2026-11-17, pm-scrum-master):** Add the `notification_digests.abandoned_at` schema change (new migration) or keep log-only abandonment reporting? Owner: pm-data.
- **NEW (2026-11-17, pm-scrum-master):** Set the date or criterion to promote the mobile lint rules from warn to error (issue #3584 blocks on it). Owner: pm-frontend.
- **NEW (2026-11-17, pm-scrum-master):** Merge, close or defer the stalled PRs #2555 and #2559 (now ~110 days). Owner: pm-tech-lead.
- **NEW (2026-11-17, pm-scrum-master):** Prioritize the swagger-ui egress fix (#2966) ahead of backend-touching backlog work so cloud-runner compile is unblocked. Owner: pm-devops.
- **NEW (2026-11-17, pm-data):** Define 'abandoned' semantics and retention — soft-terminal column vs. dead-letter table. Owner: backend/architect.
- **NEW (2026-11-17, pm-data):** Choose the canonical analytics event schema and naming convention, and the mobile analytics sink. Owner: pm/frontend lead.
- **NEW (2026-11-17, pm-data):** Decide whether inactivity should be computed from `refresh_tokens` or from a dedicated `last_active_at` column. Owner: backend/architect.

---

## Decisions logged 2026-11-21 (Phase 1.6 — pm-scrum-master + pm-backend)

- **NEW (2026-11-21, pm-backend):** Webhook route handlers must declare signature verification BEFORE any RLS/DB extractor — is this enforced via a lint, a review rule, or an axum extractor-ordering convention? The three split modules (#3659/#3685/#3686) landed without closing this ordering hazard. Owner: pm-tech-lead.
- **NEW (2026-11-21, pm-backend):** Quarantine-aging policy — every quarantined test must have an owner + deadline, or auto-delete at N days. Release-248 (#3675) just added a new set without aging rules. Owner: pm-qa.
- **NEW (2026-11-21, pm-backend):** Reviewer-slot rotation for large-scope feature PRs — the accounting MVP trio (#2555/#2559 just closed via #3661) sat 110+ days on reviewer starvation; capture the learning in policy. Owner: pm-tech-lead.
- **NEW (2026-11-21, pm-scrum-master):** Promote-or-close policy for drafts open >72h — 4 drafts (#3687/#3688, #3676/#3677) + dependabot #3668 + search-drainer #3682 form a 6-PR open overhang this run. Owner: pm-scrum-master.
- **NEW (2026-11-21, pm-scrum-master):** Reset `_bmad-output/implementation-artifacts/sprint-status.yaml` with the next hardening-track sprint goal — the current sprint is fully 'done' and no longer reflects the work being merged (refactor splits, review follow-ups, churn characterization). Owner: pm-tech-lead.

---

## Decisions logged 2026-11-22 (Phase 1.6 — pm-scrum-master + pm-frontend)

- **NEW (2026-11-22, pm-scrum-master):** Harden or soften the 72h draft close policy — owner: pm-scrum-master
- **NEW (2026-11-22, pm-scrum-master):** Decide whether to defer or hold the 2026-12-01 mobile i18n lint flip — owner: pm-frontend + pm-qa
- **NEW (2026-11-22, pm-frontend):** Whether to defer the 2026-12-01 mobile i18n lint flip by one sprint if burn-down is incomplete on 2026-11-29 — owner: pm-frontend + pm-qa
- **NEW (2026-11-22, pm-frontend):** Whether every form Submit handler needs an MSW e2e-smoke assertion before merge (carried from 2026-10-28, still unresolved) — owner: pm-qa + pm-tech-lead


---

## Decisions logged 2026-11-23 (Phase 1.6 — pm-scrum-master + pm-qa)

- **NEW (2026-11-23, pm-scrum-master):** Promote-or-close deadline for the 7 draft i18n PRs (#3739/#3740/#3741/#3742 reality-web+ppt-web locale work, #3676 mobile-rn raw status) — set 2026-11-29 as the hard date to leave a weekend of CI drainage before the 2026-12-01 lint flip. Owner: pm-scrum-master + pm-frontend.
- **NEW (2026-11-23, pm-qa):** Mandate a #[cfg(test)] block (or paired *_tests.rs diff) for every PR touching push/apns.rs, push/fcm.rs, or push/worker.rs — three single-file source-only fixes landed this window (#3725, #3726, #3731). Owner: pm-qa + pm-backend.
- **NEW (2026-11-23, pm-qa):** Investigate the 50% no-test-diff rate on this window's merged PRs (12/24). Some are legitimately test-less (screen-doc, locale JSON) but the push-stack cluster + #3735 (email dispatch), #3737 (voice OAuth 503), #3722 (voice OAuth rate limiter — commit message claims tests but the diff shows source-only) need per-PR classification. Owner: pm-qa.

---

## Decisions logged 2026-11-24 (Phase 1.6 — pm-scrum-master + pm-devops)

- **NEW (2026-11-24, pm-scrum-master):** Mobile-RN i18n flip carve-out policy — if drafts #3676 (raw status) + #3677 (hardcoded button labels) do not land by 2026-11-29, do we flip warn→error anyway and quarantine those two files via a scoped lint carve-out, or extend the 2026-12-01 deadline by one sprint? Owner: pm-frontend (sign-off: pm-scrum-master).
- **NEW (2026-11-24, pm-scrum-master):** push/* test-diff mandate — require `#[cfg(test)]` inline block OR paired `*_tests.rs` diff for every PR touching services/push/apns.rs, services/push/fcm.rs, or services/push/worker.rs. Owners: pm-qa + pm-backend.
- **NEW (2026-11-24, pm-devops):** KMP + swagger-ui cloud-runner unblock path — pick between (a) vendor swagger-ui assets locally, (b) allowlist the egress target in the proxy, or (c) pre-cache the dist in the sandbox base image. Each unblocks 4+ structurally unclaimable items. Owner: pm-devops.
- **NEW (2026-11-24, pm-devops):** Quarantine burn-down cadence — fixed per-week quota vs. sprint-boundary flush vs. per-owner contracts (193 pm-backend / 6 pm-devops / 2 pm-security rows, all due 2027-02-19). Owner: pm-devops (with pm-tech-lead).
- **NEW (2026-11-24, pm-devops):** push/* CODEOWNERS entry (pm-backend + pm-qa) — add a reviewer-attachment rule so push-subtree PRs auto-request the right pair. Owner: pm-devops.

---

## Decisions logged 2026-11-25 (Phase 1.6 — pm-scrum-master + pm-security)

- **NEW (2026-11-25, pm-scrum-master):** Go/no-go on the 2026-12-01 i18n warn→error flip (or one-week slip) if mobile-RN drafts #3676/#3677 are unresolved by 2026-11-29. Owner: pm-frontend.
- **NEW (2026-11-25, pm-scrum-master):** Unblock or formally defer mobile-native KMP track 3 (#2652 + #2966). Record the choice in this file. Owner: pm-devops.
- **NEW (2026-11-25, pm-scrum-master):** Close or revive the stale UC-ACC-05 PRs #2555 and #2559 (open since 2026-07-28). Owner: pm-tech-lead.
- **NEW (2026-11-25, pm-scrum-master):** Add `PersonMonthsScreen.tsx` and `backend/servers/api-server/src/routes/person_months.rs` to the watch list after UC-10 (#3775) churn (444 and 436 lines this run). Owner: pm-tech-lead.
- **NEW (2026-11-25, pm-security):** Allow residents to read other units' person-month counts in the same org, or restrict to own-unit / manager? Owner: pm-product.
- **NEW (2026-11-25, pm-security):** For a second co-resident pending submission on the same (unit, year, month), reject, keep audit trail, or merge? Owner: pm-product.
- **NEW (2026-11-25, pm-security):** Is `FORCE RLS` on `person_month_submissions` (and routing repo calls through the RLS connection) a UC-10 release blocker, or hardening item? Recommendation: hardening item, land this sprint. Owner: pm-security.

## Decisions logged 2026-11-28 (Phase 1.6 — pm-scrum-master + pm-data)

- **NEW (2026-11-28, pm-scrum-master):** Merge, rebase or close ACC PRs #2555 and #2559 (open since July 2026). Owner: pm-product-owner.
- **NEW (2026-11-28, pm-scrum-master):** Is #3794 (report generation / workflow automation) in scope for the Hardening sprint, or next? Owner: pm-product-owner.
- **NEW (2026-11-28, pm-scrum-master):** Accept or adjust the 2027-02-19 quarantine burn-down deadline if the weekly pace stays at 0. Owner: pm-tech-lead.
- **NEW (2026-11-28, pm-data):** Metric definition for quarantine burn-down: count rows as done only when deleted, or also when moved to a gated integration lane? Owner: pm-scrum-master with pm-backend.
- **NEW (2026-11-28, pm-data):** Retention/reset policy for entity-less notification groups (nil-id event-type key), and whether to backfill or clean legacy random-key groups. Owner: pm-backend.
- **NEW (2026-11-28, pm-data):** Should `coverage.json` model Hardening workstreams, or does `sprint-status.yaml` remain the sole source (coverage.json retired for this sprint)? Owner: operator.

## Decisions logged 2026-11-29 (Phase 1.6 — pm-scrum-master + pm-integration)

- **NEW (2026-11-29, pm-scrum-master):** Close or revive stalled PRs #2555 and #2559 — restatement of a persistent backlog decision. Owner: pm-product.
- **NEW (2026-11-29, pm-scrum-master):** Cap reactive dispatcher PRs so decomposition and quarantine work gets guaranteed throughput (1 decomposition/day minimum), or let dispatcher churn continue at 33 PRs/day? Owner: pm-tech-lead.
- **NEW (2026-11-29, pm-scrum-master):** Approve the dated quarantine burn-down series format and location (yaml under `.research/management/` vs `.github/quarantine/`). Owner: pm-devops.
- **NEW (2026-11-29, pm-integration):** Make `API_BASE_URL` a required startup variable (fail at boot) instead of per-request CONFIG_ERROR 500 (after #3900). Owner: pm-devops / pm-backend.
- **NEW (2026-11-29, pm-integration):** Set a deprecation deadline for body-only webhook signatures on per-portal receivers (the legacy path differs from the stricter PORTAL_WEBHOOK_SECRET receiver that enforces the timestamp). Owner: pm-security.
- **NEW (2026-11-29, pm-integration):** Re-issue and rotate existing `portal_connection` rows created before #3900 (webhook URLs may be on the `api.ppt.example.com` placeholder domain). Owner: pm-tech-lead.

## 2026-12-01 — new decisions needed

- **2026-12-01** (pm-scrum-master): Add mobile App.tsx and workflow_executor.rs as watch items (items_total 6->8), or keep the list at 6 - owner: pm-tech-lead
- **2026-12-01** (pm-scrum-master): Close the PRs stalled for 100+ days (#2559, #2555) and re-slice the work, or revive them - owner: pm-scrum-master with pm-backend
- **2026-12-01** (pm-scrum-master): Park the mobile-native track for this sprint or fund the KMP egress fix - owner: pm-devops
- **2026-12-01** (pm-backend): Do we fail closed on SMTP without TLS in production (#3981 currently only warns)? — owner: pm-security
- **2026-12-01** (pm-backend): Should the integrations WorkflowExecutor keep its send_email and send_notification actions at all, or should it be restricted to actions it can really perform? — owner: pm-architect
- **2026-12-01** (pm-backend): Do we merge #3288 first or decompose vote.rs first? — owner: pm-tech-lead

## 2026-12-02 — new decisions needed

- **2026-12-02** (pm-scrum-master): Accept, split, or reject the large batch #3985 (30 expert reviews, 54 fixes) — owner: pm-security
- **2026-12-02** (pm-scrum-master): Adopt policy of batching Expo 58 bumps with SDK upgrade, or close them and let dependabot reopen — owner: pm-tech-lead
- **2026-12-02** (pm-scrum-master): Decide whether the cloud runner gets KMP build capability, or mobile-native items move to a non-cloud track — owner: pm-devops
- **2026-12-02** (pm-frontend): Merge, defer, or pin the vitest 4→5 major bump (#3447) given 4-app blast radius — owner: pm-tech-lead
- **2026-12-02** (pm-frontend): Whether to require #3985 split into smaller PRs before frontend review — owner: pm-tech-lead

## Decisions needed (surfaced 2026-12-04)

- **DN-2026-12-04-a** — Approve the supervisor model for the #3794 report-generation and workflow-automation workers (fire-and-forget → JoinSet + log-on-abort + health counter + restart policy) and require it as a merge-gate for every new background worker. Owner: pm-tech-lead. Context: #3996 flagged the fire-and-forget workers; pm-qa opened a worker-supervision contract test.
- **DN-2026-12-04-b** — Disposition for ACC-05 stalled reviews deferred by #3992: reassign to a fresh reviewer, close the PRs and re-open the backlog items, or escalate to dedicated security review. Owner: pm-scrum-master.
- **DN-2026-12-04-c** — Adopt a CI migration-uniqueness lint (grep `backend/migrations/` for duplicate four-digit prefixes) as a required check — accept the modest CI budget bump to prevent the #3996 dup 00252 class of defect. Owner: pm-devops.

## Decisions needed (surfaced 2026-12-07)

- **DN-2026-12-07-a** — Which migration number automation_engine takes (PR #4024 picks 00254). Decide whether this is a rename or forward-fix, given any dev/staging DBs that may already have applied 00252 under either filename. Owner: pm-backend.
- **DN-2026-12-07-b** — Should a maintainer with admin rights merge PR #4024 now, or wait for the 2-minute auto-approve gate? If CI cannot go green because of this very bug, authorise an admin-override merge. Owner: pm-devops.
- **DN-2026-12-07-c** — Should the dispatcher pause new claims until CI is green? It currently shows 0 claimed, so the question is whether to add an auto-detect for a wedged CI. Owner: pm-tech-lead.
- **DN-2026-12-07-d** — Whether next sprint includes an analytics instrumentation and event taxonomy story, or analytics stays out of scope (pm-data lens). Owner: pm-scrum-master.

## Decisions needed (surfaced 2026-12-08)

- **DN-2026-12-08-a** — Allow a time-boxed cargo-deny advisory ignore (serde_json) or admin-merge for #4024/#4025 to break the CI deadlock, or wait for a clean upstream bump. Owner: pm-security / pm-devops.
- **DN-2026-12-08-b** — Re-baseline the release-248 quarantine burn-down (198 remaining, 2027-02-19 deadline) or add implementer capacity beyond pm-backend. Owner: pm-tech-lead.
- **DN-2026-12-08-c** — Mobile-native KMP: fund the egress allow-list or defer Track 3 out of this sprint. Owner: pm-devops.
- **DN-2026-12-08-d** — Close or merge the stalled PRs #2555 and #2559 (open 132 days). Owner: pm-scrum-master.
- **DN-2026-12-08-e** — Should the voice-OAuth per-user rate limit move from the in-process map to Redis so it holds across replicas? Owner: pm-backend.
- **DN-2026-12-08-f** — Should refresh-token DB-write failure trigger a retry or a reconcile path? Owner: pm-tech-lead.
- **DN-2026-12-08-g** — Should api-validation be decoupled from cargo-deny so contract checks run when dependency advisories fail? Owner: pm-devops.

## Decisions needed (surfaced 2026-12-09)

- **DN-2026-12-09-a** — Choose the single canonical CI-unblock PR (#4027 / #4028 / #4030) and close the duplicates with a link to the winner. Owner: pm-devops.
- **DN-2026-12-09-b** — Split #4029 (rounds 18-37, large multi-feature) into single-purpose PRs, or merge whole after rebase onto a green `dev`. Owner: pm-tech-lead.
- **DN-2026-12-09-c** — Allow a time-boxed `deny.toml` advisory ignore (serde_json / pin-project-lite) if a clean upstream bump cannot land, with expiry and pm-security sign-off. Owner: pm-security.
- **DN-2026-12-09-d** — Which single PR is the canonical cargo-deny/lockfile fix, and may `deny.toml` carry a time-boxed advisory ignore if no patch exists? Owner: pm-devops with pm-security sign-off.
- **DN-2026-12-09-e** — Resolve the self-approval limitation (#3215) so the dispatcher's approved PRs can merge once the base is green. Owner: pm-devops.
- **DN-2026-12-09-f** — Dedicated capacity + gated integration-test lane to hit 0 quarantine rows by 2027-02-19, or formally renegotiate the deadline. Owner: pm-backend.
- **DN-2026-12-09-g** — Extend or reshape the modules-under-watch list to cover current churn hotspots (`common/tasks.rs` 366, `financial.rs` 243, `automation.rs` 204), or explicitly accept the churn. Owner: pm-tech-lead.

## Decisions needed (surfaced 2026-12-12)

- **DN-2026-12-12-a** — Adopt a hot-path test-coverage ratchet on backend.yml that fails a PR touching security/auth/billing without a regression-test file delta (direct response to the #4058 fix-to-test-map finding: 35/52 untested P1 fixes). Owner: pm-tech-lead.
- **DN-2026-12-12-b** — Approve either the 18–24 rows/wk quarantine surge target for W4–W10, or activate the 17/wk-with-re-triage fallback for the ~28-row slip. Decision needed before W1 ends (2026-12-19). Owner: pm-scrum-master.
- **DN-2026-12-12-c** — Track-3 (mobile-native) rescope-vs-unblock-date: assign a concrete pm-devops owner-and-date for #2652/#2966 OR formally re-scope the 4 KMP items out of this sprint (blocked ~21 days). Owner: pm-scrum-master.
- **DN-2026-12-12-d** — Whether the SSO decomposition counter should carry a "first-seam carved" partial-done signal (PR #4053 extracted role-mapping into sso/roles.rs but did not complete sso.rs decomposition). Owner: pm-tech-lead.

## 2026-12-14 — Phase 1.6 (pm-scrum-master + pm-devops)

- [ ] Approve quarantine-cadence cron placement — owner: pm-devops
- [ ] Approve 'seam carve' partial-credit rule for Track-1 modules-under-watch counter — owner: pm-tech-lead
- [ ] Approve closing mobile-native-disposition + re-evaluate-track-3 open actions now that rescope is formalized — owner: pm-scrum-master
- [ ] Approve a weekly quarantine-cadence cron workflow — owner: pm-devops
- [ ] Approve opening a fresh cloud-runner KMP egress tracking issue (replacing the closed #2652) with owner=pm-devops + 2027-Q1 date — owner: pm-scrum-master

## 2026-12-15 — Phase 1.6 (pm-scrum-master + pm-security)

- [ ] Pick canonical migration-collision PR among #4006/#4018/#4019/#4024/#4025 and close the other four — owner: pm-backend
- [ ] Formally close or move legacy #2555/#2559 (invoice/pay-by-square, 139d stale) — owner: pm-scrum-master
- [ ] Confirm quarantine `registry.toml` ↔ sprint-status `items_completed` invariant (hard ±1 CI assert) — owner: pm-devops
- [ ] Approve 'unknown-FK → typed 400' as a cross-server sanitization policy (docs/api/error-sanitize-policy.md) — owner: pm-tech-lead
- [ ] Slot the 2 pm-security RLS quarantine rows into the pm-qa W2 slice (2026-12-19 → 2026-12-26) OR formally bump `due` with pm-security sign-off — owner: pm-scrum-master

## 2026-12-19 — Phase 1.6 (pm-scrum-master + pm-tech-lead)

- [ ] Decide whether to add a lightweight 'ad-hoc hardening / code-review fixes' workstream to current_sprint so merged non-tracked PRs are counted — owner: pm-scrum-master
- [ ] Decide whether to prioritize decomposing PortfolioListPage.tsx and saved_search_alerts.rs now, or accept them as hotspots until the next churn cycle — owner: pm-tech-lead
- [ ] Choose saved-search cursor and watermark semantics: tuple cursor, DB-snapshot watermark, and whether cadence gets its own column — owner: pm-backend (pm-tech-lead ADR)
- [ ] State the worker deployment model (single-instance vs advisory-lock/leader-elected) for all background workers — owner: pm-tech-lead with pm-devops
- [ ] Adopt a rule that bug-fix PRs, DB-error-propagation fixes in particular, ship with a regression test — owner: pm-tech-lead with pm-scrum-master

## 2026-12-20 — Phase 1.6 (pm-scrum-master + pm-backend)

- [ ] Decide the pagination fix shape for #4215: composite `(published_at, id)` tuple keyset vs monotonic sequence column — owner: pm-tech-lead / pm-backend
- [ ] Decide whether #4213 closes the SSO modules-under-watch item (counter 2/6 → 3/6) or whether further seams are required — owner: pm-tech-lead
- [ ] Decide whether the 2027-02-19 quarantine deadline is realistic at the current burn rate or whether to plan an extension / batch conversion — owner: pm-backend / pm-devops
- [ ] Decide whether to enforce single-replica for background workers at deploy time or add advisory-lock leader election in code — owner: pm-devops / pm-backend

## 2026-12-22 — Phase 1.6 (pm-scrum-master + pm-frontend)

- [ ] Whether frontend/mobile hardening stays outside the sprint counters or gets its own tracked workstream — owner: pm-scrum-master
- [ ] Keep or close the stale stacked UI PRs #3262 and #3272 (targeted at non-dev branches, last updated 2026-11-04) — owner: pm-tech-lead
- [ ] Close #3215 as resolved (merging is clearly working), or keep as live blocker — owner: pm-devops
- [ ] Commit an owner and date for the KMP egress unblock, or leave the 4 items parked — owner: pm-devops
- [ ] Set a fixed quarantine allocation per dispatcher cycle for January (≥17 rows/week) — owner: pm-scrum-master with pm-backend
- [ ] Triage needs-human-judgement stalled-PR backlog entries (6: #2555, #2559, #4018, #4019, #4024, #4025) — several look superseded from titles — owner: pm-tech-lead

## 2026-12-23 — Phase 1.6 (pm-scrum-master + pm-qa)

- [ ] Assign a named person to resolve PR #4245 / issue #4254 (code-review-mobile-offline-4xx-drop) — the dispatcher has stopped rebasing it after 3 non-mechanical conflict failures — owner: pm-scrum-master
- [ ] Whether PR #4245 is release-blocking for the next mobile cut (QA recommends yes — dev lacks the fix today) — owner: pm-product
- [ ] Whether the Postgres-backed HTTP-level login-enumeration test is required before the next release (QA recommends a fast follow, not a blocker — fix is already on dev) — owner: pm-security
- [ ] Confirm the SSO decomposition meets DoD at #4253 (mod.rs 216 lines) and advance the modules-under-watch counter to 3/6 — owner: pm-tech-lead
- [ ] Relabel the 2 `ready` KMP backlog items as `parked`/`gated`, since Track 3 was rescoped out and the cloud runner cannot claim them — owner: pm-scrum-master

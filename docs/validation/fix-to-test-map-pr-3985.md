# Fix-to-Test Map — PR #3985

> **Parent:** See `docs/CLAUDE.md` for use-case overview and `docs/validation/edge-cases.md` for the error-path catalog.

PR #3985 (`fix: 30 expert reviews — 54 security/correctness fixes + simplify`, merged into `dev`) landed a large hardening batch: 122 raw findings → 55 confirmed → **54 fixes** across **115 changed files**, plus a `/simplify` pass.
This document maps each shipped fix to the regression test that guards it, or justifies the absence.
It exists because the fix-to-test ratio is low (~0.35 by the PR's own count: 19 new/changed test cases against 54 fixes), and an un-tested fix silently re-regresses the next time its file is refactored — several of these files have been hotfixed before (the PR notes the MFA RLS conversion "landed broken and had to be hotfixed (PR #1287)").

## How to read this

- **Status** — `Covered` (a regression test in this PR exercises the fixed behavior and would fail on the pre-fix code), `Partial` (a test touches the changed surface but does not assert the specific security/correctness property), `None` (no test in this PR).
- A `None` row is not automatically a defect: pure config/CI, perf-only, and startup-wiring changes are hard or pointless to unit-test, and are justified inline.
- "Regression test" lists only tests **added or modified in this PR**. Pre-existing suites that happen to cover adjacent code are noted as such but were **not extended** to cover the new property, so they do not guard the fix against the specific regression.

## Headline finding (QA risk)

Coverage is **bimodal**, and it is inverted against severity:

- **Frontend / mobile data-shape + XSS fixes are well covered** (15 of ~15 FE/mobile fixes have a dedicated regression test).
- **Backend security / authorization and payments / accounting correctness fixes are almost entirely un-tested** — insurance authz, member-grant revocation, meter submission authz, all four OAuth fixes, Reality SSO state-binding, MFA rate-limits, platform-admin token kind, the four payment-matching atomicity fixes, both accounting-draft fixes, the RLS-connection schedule fix, the three COUNT-placeholder fixes, and the `/auth/refresh` cookie re-issue all shipped with **no regression test**.

That is the opposite of where the risk sits: these are the highest-severity, RLS/authorization-sensitive paths, and they are exactly the ones a future refactor can silently re-break with a green test suite. The follow-up backlog at the bottom lists the tests that should be back-filled, in priority order.

## Coverage summary

| Category | Fixes | Covered | Partial | None |
|----------|:-----:|:-------:|:-------:|:----:|
| Security / authorization | 22 | 4 | 1 | 17 |
| Correctness (backend) | 15 | 0 | 0 | 15 |
| Frontend / mobile | 13 | 11 | 1 | 1 |
| CI / release | 2 | 0 | 0 | 2 |
| **Total** | **52\*** | **15** | **2** | **35** |

\* 52 fixes itemized below from the PR description; the PR states 54. The 2-item delta is compound findings folded into the `/simplify` pass (e.g. the shared sentiment wire mapping spans alerts + trend chart) that do not map to a distinct behavioral change. Covered-fraction ≈ **15/52 = 0.29** (0.33 counting partials) — consistent with the PR's self-reported ~0.35.

---

## Security / authorization

| # | Fix | Source | Regression test (this PR) | Status | Notes / justification |
|:-:|-----|--------|---------------------------|:------:|-----------------------|
| 1 | `create_guest` can't attach a guest to another org's booking | `rental/guests.rs`, `rental/bookings.rs`, `routes/rentals.rs` | — | **None** | `rental_guest_ical_enum_decode_tests.rs` was updated for the new `get_guests_for_booking(org, booking_id)` signature but asserts enum decode, not the cross-org attach denial. No negative test that a foreign-org `booking_id` is rejected. **Back-fill.** |
| 2 | Guest reads scoped to the guest's org | `rental/guests.rs` | `rental_guest_ical_enum_decode_tests.rs` (signature now takes `org`) | **Partial** | Test exercises the org-scoped query path but asserts status-enum decode only, not that a cross-org read returns empty/denied. |
| 3 | Guest reports scoped to the guest's org | `rental/reports.rs` | — | **None** | Back-fill a cross-org report-access denial test. |
| 4 | Non-managers can only edit/delete their own **draft** insurance claims | `routes/insurance.rs` (+93) | — | **None** | High-value authz change, no test. **Back-fill** (non-manager edits own draft = ok; others' draft / non-draft = 403). |
| 5 | Non-managers can never set claim `status` / `approved_amount` | `routes/insurance.rs` | — | **None** | Field-level authz, no test. **Back-fill.** |
| 6 | Demoting/removing a member revokes matching `user_memberships` manager grants | `routes/organizations/members.rs`, `repositories/membership.rs` | — | **None** | No test that the grant row is gone after demote/remove. **Back-fill** (privilege-retention is a classic silent regression). |
| 7 | Residents can't submit `automatic` (auto-approved) meter readings | `routes/meters.rs` (+82) | — | **None** | Authz/escalation gap, no backend test. The new FE `ReadingValidationCard.test.tsx` covers only the XSS fix (#20), not submission authz. **Back-fill.** |
| 8 | Residents can't submit readings for units they're not linked to | `routes/meters.rs` | — | **None** | **Back-fill** cross-unit submission denial. |
| 9 | `DELETE /documents/by-file-key` only accepts keys in the caller's own upload namespace | `routes/documents/core.rs` | `documents_core_crud_tests.rs::delete_by_file_key_rejects_key_not_uploaded_by_caller`; `document_access_test.rs::direct_upload_key_is_scoped_to_org_and_uploader` + `..._rejects_other_keys` (incl. traversal) | **Covered** | Strong: integration 403 test for foreign/other-member keys + unit tests for the key-scoping helper, including `../` traversal. |
| 10 | OAuth auth code bound to the authenticating client | `services/oauth.rs`, `repositories/oauth.rs` | — | **None** | No test that a code issued to client A is rejected at client B. **Back-fill (high).** |
| 11 | Concurrent refresh can't fork token chains | `services/oauth.rs`, `repositories/oauth.rs` | — | **None** | Concurrency-sensitive; hard but testable with two parallel refreshes. **Back-fill.** |
| 12 | Suspended / non-active users can't get tokens | `services/oauth.rs`, `routes/admin/users_lifecycle.rs` | — | **None** | **Back-fill.** |
| 13 | Suspension revokes OAuth grants | `routes/admin/users_lifecycle.rs` | — | **None** | **Back-fill.** |
| 14 | Reality SSO `state` bound to the initiating browser via a short-lived cookie | `reality-server/routes/sso.rs` (+119), `reality-server/extractors/auth.rs` | — | **None** | CSRF-class fix, no test. **Back-fill** (missing/mismatched cookie ⇒ reject). |
| 15 | MFA login checks table recovery codes (atomic single-use) | `repositories/two_factor_auth.rs`, `routes/mfa.rs` | `mfa_recovery_codes_tests.rs::recovery_code_is_consumed_once` (+ `concurrent_rotations_leave_one_batch`) | **Covered** | Asserts consume-once then second consume fails, and list is empty after. |
| 16 | Regeneration invalidates old recovery codes | `routes/mfa.rs`, `routes/admin/mfa/recovery.rs` | `mfa_recovery_codes_tests.rs::regenerate_replaces_enrollment_codes`, `rotation_under_rls_retires_old_codes`; `mfa_regenerate_backup_codes_rls_scope_tests.rs` (rewrites only caller's row) | **Covered** | RLS-scope + old-code retirement both asserted. |
| 17 | Rate limit on admin MFA step-up | `routes/admin/mfa/mod.rs`, `routes/rate_limit.rs` | — | **None** | No test that the Nth attempt is throttled. **Back-fill.** |
| 18 | Rate limit on MFA disable / regenerate | `routes/admin/mfa/disable.rs`, `routes/admin/mfa/recovery.rs` | — | **None** | **Back-fill.** |
| 19 | Argon2 moved to `spawn_blocking` behind a semaphore | `services/totp.rs`, `state.rs` | — | **None** | Perf/concurrency hardening; no behavioral regression test is practical. **Justified absence** (would need a load/latency test, out of unit scope). |
| 20 | Meter-photo stored XSS on the manager validation screen | `ppt-web ReadingValidationCard.tsx` | `ReadingValidationCard.test.tsx` (rejects `javascript:` URL; safe https ⇒ `target=_blank rel=noopener noreferrer`) | **Covered** | Strong, dedicated regression test. |
| 21 | Admin audit IP truncation | `admin-core/audit.rs` (+51) | — | **None** | Low-risk formatting; a truncation unit test is cheap. **Back-fill (low).** |
| 22 | Platform-admin check accepts real (`kind=platform`) tokens; rejects explicit non-super-admin roles | `routes/platform_admin/mod.rs`, `admin-core/extractor.rs` | — | **None** | Token-kind authz, no test. **Back-fill (high)** — this is an auth gate. |

## Correctness (backend)

| # | Fix | Source | Regression test (this PR) | Status | Notes / justification |
|:-:|-----|--------|---------------------------|:------:|-----------------------|
| 23 | `/auth/refresh` re-issues the rotated refresh cookie (was replaying a revoked one) | `routes/auth/mod.rs` (+162) | — | **None** | Core auth correctness, no test asserting the Set-Cookie carries the rotated token. **Back-fill (high).** |
| 24 | COUNT with unbound placeholder — buildings search | `repositories/building.rs` | — | **None** | A pagination/total-count test with a filter would guard it. **Back-fill.** |
| 25 | COUNT — admin org list | `repositories/platform_admin.rs` | — | **None** | **Back-fill.** |
| 26 | COUNT — support user search | `repositories/platform_admin.rs` | — | **None** | **Back-fill.** |
| 27 | Form submission totals | `repositories/form/submissions.rs` | — | **None** | **Back-fill.** |
| 28 | Portfolio analytics tables/enum reconciled | `models/portfolio_analytics.rs`, migration `00252` | — | **None** | Schema reconciliation; a decode/round-trip test over the reconciled enum would guard it. **Back-fill.** |
| 29 | Payment matching: no double-apply on sibling suggestions / overpayments | `repositories/financial.rs`, `services/accounting.rs` | — | **None** | Money-correctness, no test. **Back-fill (high).** |
| 30 | No duplicate allocations | `repositories/financial.rs` | — | **None** | **Back-fill (high).** |
| 31 | Transactional confirm/reject | `services/accounting.rs`, `routes/accounting/matches.rs` | — | **None** | Partial-failure rollback is untested. **Back-fill (high).** |
| 32 | Atomic `record_payment` | `services/accounting.rs` | — | **None** | **Back-fill (high).** |
| 33 | Multiple un-numbered invoice drafts allowed (partial unique index) | `repositories/accounting.rs`, migration `00253` | — | **None** | A test creating two un-numbered drafts (ok) + two numbered dupes (reject) would guard the new index. **Back-fill.** |
| 34 | Draft PATCH can't set `status` / `number` / `paid_amount` | `accounting-server/routes/invoices.rs` (+128) | — | **None** | Field-level write guard, no test. **Back-fill.** |
| 35 | Report schedule CRUD runs on the RLS connection (FORCE RLS made it fail) | `routes/reports/schedules.rs` (+310), `repositories/report_schedule.rs` | — | **None** | Large change to an RLS-sensitive path; no test that CRUD succeeds under FORCE RLS and stays org-scoped. **Back-fill (high).** |
| 36 | Redis pub/sub wired at startup so WebSocket channels deliver (fail-soft) | `api-server/main.rs`, `state.rs` | — | **None** | Startup wiring; fail-soft path is hard to unit-test. **Justified absence** (would need an integration harness with Redis up/down). |
| 37 | UTF-8 panic in message-thread previews | `db/models/messaging.rs` | — | **None** | Cheap to guard: a preview-truncation test over a multi-byte string at the boundary. **Back-fill (low-effort, recommended).** |

## Frontend / mobile

| # | Fix | Source | Regression test (this PR) | Status | Notes / justification |
|:-:|-----|--------|---------------------------|:------:|-----------------------|
| 38 | Sentiment alerts + trend chart read the snake_case wire shape | `ppt-web sentiment/*.tsx`, `types.ts` | `SentimentAlertsPanel.test.tsx` (renders from snake_case wire); `SentimentTrendChart.i18n.test.tsx` (snake_case fixture) | **Covered** | |
| 39 | AI chat send (snake_case wire; no `undefined` appended; per-page cache keys) | `ppt-web ai-chat/useAiChat.ts`, `types.ts` | `useAiChat.test.tsx` (normalizes snake_case; appends real messages); `ChatInterface.firstMessage.test.tsx` (`user_message`/`assistant_message` envelope) | **Covered** | |
| 40 | MFA step-up hits `/admin/mfa/verify`, not the setup-completion route | `ppt-web auth/mfaVerify.ts` | `mfaVerify.test.ts` (asserts `.../api/v1/admin/mfa/verify`) | **Covered** | |
| 41 | Outage edit timezone shift (local wall-clock round-trip) | `ppt-web EditOutagePage.tsx`, `@ppt/shared formatting.ts` | `EditOutagePage.test.ts` (`formatDateTimeLocalInput` round-trips + empty on bad/missing) | **Covered** | Logic extracted to `@ppt/shared` and tested there. |
| 42 | Outage severity values (server accepts only low/medium/high/critical) | `ppt-web outages/*.tsx`, `types.ts`, `@ppt/api-client outages` | `OutageCard.test.tsx` (high/medium/low styles); `OutageList.test.tsx`; `api.body.test.ts` (`severity: 'high'/'medium'`) | **Covered** | Pre-fix every create failed; tests now pin the valid enum. |
| 43 | ui-kit Modal `aria-hidden` | `ui-kit/Modal.tsx` (+5) | — | **None** | a11y attribute; no Modal a11y test added. **Back-fill (low).** |
| 44 | Reality listing search params + response shape | `reality-api-client listings/*`, new `listings/wire.ts` | `reality-api-wire.test.ts::buildListingSearchQuery` (snake_case params) + `mapListingSearchResponse` (envelope → `PaginatedListings`) | **Covered** | |
| 45 | Reality favorites toggle body | `reality-api-client favorites/hooks.ts`, `types.ts` | — | **Partial** | `reality-api-wire.test.ts` covers listings + saved-search wire but **not** favorites toggle body. New types/hooks shipped untested. **Back-fill.** |
| 46 | Reality saved searches shape / routes | `reality-api-client`, `reality-web saved-searches/page.tsx`, `repositories/reality_portal/searches.rs` | `reality-api-wire.test.ts` (saved-search criteria round-trip + wire `PortalSavedSearch` → client shape) | **Covered** | FE wire mapping covered; the backend `searches.rs` change itself has no test. |
| 47 | Reality tenant-config API base resolution | `reality-web tenant-config.ts`, `server-api-base.ts`, `middleware.ts` | `server-api-base.test.ts` (`REALITY_API_INTERNAL_URL` precedence; ignores `API_INTERNAL_URL`) | **Covered** | |
| 48 | Mobile outages list/detail field shapes | `mobile outages/*.tsx` | `OutagesScreen.transforms.test.ts` (7 cases: commodity/severity/status narrowing, actual-vs-scheduled window, open-ended end); `OutagesScreen.i18n.test.tsx` | **Covered** | Thorough transform coverage. |
| 49 | Mobile news detail field shapes | `mobile news/ArticleDetailScreen.tsx`, `NewsScreen.tsx` | `ArticleDetailScreen.test.tsx` (`{article}` envelope; excerpt fallback; flat-body error; minimal) | **Covered** | |
| 50 | Mobile unrecoverable 401 ends the session | `mobile hooks/useApi.ts`, `contexts/AuthContext.tsx` | `useApi.test.ts` (6 cases: reject ⇒ `SessionExpiredError`, no token, once per concurrent 401, **not** on network error / 5xx / concurrent rotation); `AuthContext.login-logout.test.tsx` | **Covered** | Strongest FE coverage in the PR — guards both the fix and its false-positive boundaries. |

## CI / release

| # | Fix | Source | Regression test (this PR) | Status | Notes / justification |
|:-:|-----|--------|---------------------------|:------:|-----------------------|
| 51 | api-validation breaking-change check actually runs | `.github/workflows/api-validation.yml` | — | **None** | CI workflow logic; not unit-testable in-repo. **Justified absence** — validate by observing the check run on a contract-changing PR. |
| 52 | Release wait loop gets `GH_REPO` | `.github/workflows/release.yml` | — | **None** | CI config. **Justified absence** — verified by the next release run. |

---

## Follow-up test backlog (priority order)

These are the `None`/`Partial` rows whose absence is a genuine silent-re-regression risk (CI-config and perf/startup rows excluded as justified). Recommend one QA task per cluster.

**P1 — authz / auth / money (land before the next refactor of these files):**

1. OAuth: code↔client binding (#10), token-chain fork under concurrent refresh (#11), suspended-user token denial + grant revocation (#12, #13).
2. Platform-admin token-kind gate (#22) and `/auth/refresh` rotated-cookie re-issue (#23).
3. Payment-matching atomicity suite: no double-apply / duplicate allocations / transactional confirm-reject / atomic `record_payment` (#29–#32).
4. Report-schedule CRUD under FORCE RLS, org-scoped (#35).
5. Insurance draft-claim authz incl. field-level `status`/`approved_amount` guard (#4, #5).
6. Member-grant revocation on demote/remove (#6).
7. Meter submission authz: no `automatic` status, no unlinked-unit submission (#7, #8).
8. Reality SSO `state`↔cookie binding, reject on missing/mismatch (#14).
9. Rentals cross-org guest attach / read / report denial (#1, #3; harden #2).

**P2 — correctness, low effort:**

10. MFA rate-limits on admin step-up and disable/regenerate (#17, #18).
11. COUNT-with-filter totals: buildings search, admin org list, support user search, form submissions (#24–#27).
12. Accounting: two un-numbered drafts ok / numbered dupes rejected (partial index, #33); draft PATCH field guard (#34).
13. Message-thread preview UTF-8 boundary truncation (#37) — cheap.
14. Portfolio-analytics reconciled-enum decode (#28).
15. Reality favorites toggle body wire test (#45).

**P3 — low risk:**

16. Admin audit IP truncation (#21); ui-kit Modal `aria-hidden` a11y (#43).

## Agent log

- 2026-12-04 — pm-qa: built fix-to-test map for PR #3985 from the PR body + the 22 test files it touched. Covered 15/52, partial 2, none 35. Key finding: coverage is inverted against severity — FE/mobile data-shape fixes covered, backend authz + payments/accounting fixes un-tested. Produced a prioritized back-fill backlog.

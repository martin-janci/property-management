# pm-qa — 2026-12-23

> Rotation slot idx 3 (next: pm-devops @ idx 4). Synthesized by Phase 1.6 from Phase 1 inputs + today's merged PRs; static-analysis only, no CI run.

## Summary

#4252 only partly guards the account-enumeration fix (the new assertions call the DB-free `classify_login` helper, never `login()` or `POST /api/v1/users/login`), and #4253 is green on CI (test shards + security-tests + pg-integration-lane + rls-smoke all succeeded). The main QA block is PR #4245 — approved, CI green, but `mergeable_state=dirty`; release-readiness for mobile offline sync is amber-to-red until it lands. Four reality screen-map drift rows remain from 2026-12-22.

## Current focus

Land #4245 safely after #4246 and #4249, add an end-to-end SSO-only login test, and clear the four reality screen-map drift rows (merge #4233+#4248 doc sync into one PR; close #4231/#4232 as benign).

## Evidence

- **#4252** — the new `login_account_enumeration_tests` assert on `classify_login(verified: Option<Result<bool, String>>)` only; HTTP handler + route not exercised. Reintroducing an early distinct return in `login()` would pass the new tests. The behaviour fix itself had shipped in #4133 — this PR closes the IG3 gap only at the helper level.
- **#4253** — test shards, security-tests, pg-integration-lane and rls-smoke-test all succeeded against the new layout. `sso/tests.rs` and `sso_authz_tests.rs` exist and are untouched. "Byte-identical" is the PR's claim; no line-by-line move comparison was done here.
- **#4245** — reviewed by `COMMENT` bots only; #4246 and #4249 (both merged) changed the same `useOfflineSupport.ts` and its test file after the PR's approval.
- **Drift rows** — #4232 added only a test file; #4231 removed 2 lines (Server Component conversion). #4233 and #4248 changed user-visible behaviour, both with tests, neither referenced in `docs/screens/reality/`.

## Gaps

- No handler or HTTP test shows SSO-only + wrong-password + unknown-email return the same status and body; a regression that reintroduces a distinct early return in `login()` would silently pass.
- Nothing guards the timing side-channel: removing the `black_box(hash_password_blocking)` Argon2 burn on the SSO-only path would not fail the new tests.
- SSO tests cover status mapping helpers and `exchange_pm_token` but not the full `sso_callback` success path or `get_session`/`refresh_session`. Pre-dates #4253; not a regression.
- After the #4245 rebase, a combined cascade / enqueue / write-failure test case does not yet exist.

## Next actions

| # | Action | Priority | Dependency | Definition of done |
|---|---|---|---|---|
| 1 | Have a human or implementer rebase #4245 onto dev, keeping #4246 serialized enqueue and #4249 write-failure surfacing, and keeping both sides' `it()` cases | high | pm-frontend | `pm-qa-rebase-4245-offline-cascade` done; no test dropped; mobile tests + typecheck green on the new head |
| 2 | Re-review the rebased #4245 — existing approval covers head 2b37d7a only; add the combined cascade/enqueue/write-failure case | high | pm-frontend | Fresh verdict on the new SHA; combined case passes; #4254 closed |
| 3 | Add a Postgres-backed test for `POST /api/v1/users/login` comparing SSO-only / wrong-password / unknown-email responses | medium | pm-backend | Identical status and body asserted; runs in CI without `#[ignore]`; fails if the SSO-only path returns a distinct message |
| 4 | Add price-map + saved-searches screen-map Agent Log entries for PR #4233 and #4248 | medium | pm-frontend | Docs updated, `/screens validate` passes, both rows closed |
| 5 | Close the #4232 drift row as test-only; close #4231 with a one-line for-agents screen-map log entry | low | pm-frontend | Both rows resolved with a stated reason |
| 6 | Tighten drift detection to skip test-only changes and file the rows as docs-drift rather than test-gap | low | pm-tech-lead | A test-only PR such as #4232 creates no row |

## Risks

- **#4245 unmerged → dev lacks the fix** — offline edits whose parent CREATE is 4xx-rejected can stay queued and fail later. probability=medium, impact=high. mitigation: prioritise the rebase; treat as blocking the next mobile release.
- **#4245 rebase silently undoes #4246/#4249** — hand-resolving the conflict drops a test case or reverts the serialized enqueue. probability=medium, impact=high. mitigation: compare test case names before and after; require a fresh review on the new SHA.
- **Login enumeration oracle returns unnoticed** — new tests sit below the handler, so a regression at HTTP level would not fail. probability=low, impact=medium. mitigation: HTTP-level comparison test.
- **Reality screen-maps fall behind shipped behaviour** — 4 drift rows open. probability=medium, impact=low. mitigation: reconcile #4233+#4248 in one docs PR.

## Open questions

- Is the #4245 conflict only in `useOfflineSupport.test.ts` (#4254 names it) or also in `useOfflineSupport.ts` (the action-list row names that file)? Couldn't check locally — PR head not fetched.
- Who is the named human or implementer for the #4245 rebase? The task is open on `action-list.json` with no PR under its task name.
- The backlog shows 2 `ready` mobile-native-kmp items; `sprint-status.yaml` has Track 3 rescoped out. Should they stay claimable?

## Decisions needed

- Assign a named person to resolve #4245/#4254 (dispatcher stopped rebasing) — owner: pm-scrum-master.
- Whether #4245 is release-blocking for the next mobile cut (QA recommends yes) — owner: pm-product.
- Whether the HTTP-level login test is required before the next release (QA recommends a fast follow, not a blocker; the fix is already on dev) — owner: pm-security.

# Project state — 2026-12-31

## Executive summary

52 PRs merged over the ~3-day window; **no sprint counter moved**. Nearly all were post-merge-reviewed `code-review-*` landings (OAuth refresh atomicity, SSO token-cache/exp alignment, SSO outage retry semantics, residency fail-closed, signup toggle, i18n coverage, DB-error propagation in docgen/market-pricing/listing-detail, etc.) plus the branch-guard force-push anchor fix (#4343). Track 1 (watch modules) remains at 2/6 — the SSO watch module stayed in-progress through the window, with the top-3 churn hotspots all concentrated in `backend/servers/reality-server/src/routes/sso/` (pm_client.rs, tests.rs, web.rs). Track 2 quarantine burn-down shows no row movement in 11 days — 136 rows open, 50 days to 2027-02-19 deadline (19 rows/week needed). pm-integration flagged external portal syndication as still not end-to-end (payload builder wired, no outbound client).

## Sprint progress

- Sprint: Hardening & Refactor — Modules Under Watch + release-248 Quarantine Burn-down
- Track 1 (modules under watch): 2/6 (unchanged — SSO watch module still in-progress; sso.rs is now a `sso/` directory, largest non-test file sessions.rs 730 lines, all files <800 LoC)
- Track 2 (quarantine burn-down): 62/201 recorded; live registry shows 136 rows remaining (reconciliation gap flagged); 19 rows/week needed to hit 2027-02-19
- Track 3 (mobile-native): rescoped-out 2026-12-12 pending cloud-runner KMP egress unblock

## Shipped since last run

- SSO: #4297 PKCE helpers moved into sso/pm_client.rs seam, #4328 + #4345 PM-account link (closes #4336), #4331 SSO error sanitize, #4339 token-cache TTL bound by exp, #4342 SSO outage returns retryable 5xx
- Auth / Security / Integrity: #4341 atomic refresh-token rotation, #4307 residency check fails closed, #4305 signup toggle enforced, #4303 / #4310 listing-limit clamps, #4302 exact-decimal money export
- Dead code: #4309 and #4299 delete the dead api-core authz middleware
- Tooling: #4343 branch-guard force-push anchoring (closes #4284), #4308 actions/github-script 7→9 (supersedes #4165)
- Error propagation: #4346 docgen empty-LLM, #4347 market-pricing portfolio summary, #4348 listing-detail syndication fetch
- UX / i18n / contracts: 20+ ppt-web + reality-web + mobile-rn hardening PRs (financial dash loading skeletons, DSA download feedback, portfolio dead-nav guard, realtor route localization, journal/home null-on-error states, etc.)

## What's next (top 5 actions)

1. **[high]** pm-backend: resume release-248 quarantine burn-down with a gated Postgres lane batch of 20 rows; reconcile counter 62/201 to live registry (136 live) — owner: pm-backend. Deadline 2027-02-19.
2. **[high]** pm-tech-lead: ratify the watch-module graduation rule (<800 LoC, characterization tests, 14 days without churn) and assess the SSO module against it — owner: pm-tech-lead.
3. **[high]** Decide whether external portal syndication (SReality/Bezrealitky) is in scope; if not, stop enqueuing permanently-failing jobs and show the UI as unavailable — owner: pm-product-owner (pm-integration surfaced).
4. **[medium]** Add a cross-service contract check for userinfo/token/introspection between api-server and reality-server — owner: pm-qa (hand-written structs on both sides drift silently today).
5. **[medium]** Specify PM token lifecycle on Reality logout — add call to `/api/v1/oauth/revoke` or document expiry-only decision — owner: pm-security.

## Blockers

- Track 3 mobile-native backlog: rescoped-out pending cloud-runner KMP egress unblock. Owner: pm-devops.
- Watch-reality-server-routes-sso: still in-progress; graduation rule not ratified (not technically a blocker, but gating Track 1 → 3/6).

## Role focus today

- pm-scrum-master (always-on) + pm-integration (daily rotation; last ran 2026-12-18)

## Per-role one-liners

- **pm-scrum-master:** 52 PRs merged, no sprint counter moved; quarantine burn-down is the top schedule risk. Watch-module graduation rule still unratified. Dispatcher's 2026-12-31 02:37 run reports 6 claimed / 6 failed — pm-devops should check cause.
- **pm-integration:** sso/ split adds no new endpoint; #4345 link marker lives in shared users table (no api-server-side surface change). Syndication not end-to-end — #4311 only builds the payload, no outbound portal client. Reality logout does not revoke PM tokens today.

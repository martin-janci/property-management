# Project State — 2026-12-20

<sub>Last regenerated: 2026-12-20T04:05:00Z by routine · role focus today: pm-backend, pm-scrum-master</sub>

## Exec summary

Delivery sprint (Epics 6/7A/8A/10A/10B/80) closed 2026-11-21. Active sprint is the Hardening & Refactor track: modules-under-watch (2/6) and the pm-backend quarantine burn-down (142 live rows, due 2027-02-19). All 49 stories in `coverage.json` are done, so planning falls back to hardening items. Today's slice shipped 21 PRs — of which 4 moved sprint tracks (#4209 worker supervision, #4212 de-quarantine 3 DB tests, #4213 SSO pm_client+mobile seam extraction, #4214 saved-search cadence-clock/watermark split); the rest were code-review auto-fixes, screen-map syncs, and regression-test PRs.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 7/7 done (coverage scope). Modules-under-watch: 2/6 (SSO seam extracted via #4213 but `sso/mod.rs` LoC not re-measured; counter stays 2/6 until confirmed). Quarantine: 59/201 (live census 142; #4212 de-quarantined 3 db tests but registry file lags live census by ~5 rows after #4145).

## Shipped since last run

- 21 PRs merged on dev (#4203–#4225)
- #4209 pm-tech-lead supervise 4 background workers (scheduler/push/quiet-hours/digest) — closes stalled-PR issue #4189 (quarantine-SLA)
- #4212 pm-scrum-master continue quarantine burn-down — de-quarantine 3 needs-postgres db tests into CI pg lane
- #4213 pm-tech-lead extract SSO pm_client + mobile seams from `sso/mod.rs` (modules-under-watch item)
- #4214 pm-tech-lead split saved-search cadence clock from content watermark (reality-server)
- #4223 regression test for Booking.com sync DB-error propagation (api-server) — paired with #4195
- #4208 regression tests for #4194 DB-error propagation
- #4207 reconcile sprint counters to live quarantine registry
- #4216 schedule churn-hotspot decomposition
- 10 UI/i18n fixes: #4203 (MetersScreen last-reading label), #4204 (NFCAccessController), #4205 (File Dispute discard), #4206 (government-portal compliance), #4210 (compare currency-match guard), #4211 (ActionBuilder sub-label), #4218 (DEV-gated logger — committed console.error swept), #4222 (locale-aware Link on reality-web account/agency/realtor pages), #4225 (NavButton a11y role/label/selected)
- 4 screen-map syncs: #4219 (oauth-callback), #4220 (account-listing-edit), #4221 (realtor hub), #4224 (for-agents i18n)

## What's next — top 5

1. **Unblock PR #4215** (saved-search keyset matcher on (published_at, id)) — resolve non-mechanical conflict in #4228; this also closes follow-up #4217 where tie-timestamp matches are silently dropped. — owner: pm-backend / pm-tech-lead
2. **Re-measure `sso/mod.rs` LoC after #4213** and decide if modules-under-watch item flips to done (DoD: ≤250 LoC non-blank non-comment). If yes, counter advances to 3/6. — owner: pm-tech-lead
3. **Reconcile Track 2 counters** with `check-quarantine-age.py --summary` after #4212; delete 5 stale registry rows left by #4145 (fix+delete policy). — owner: pm-backend
4. **Review and merge #4227** (fix board vote wrong member id) — correctness fix with security implications; verify voter identity comes from authenticated membership not from request body; add cross-member regression test. — owner: pm-backend (with pm-security review)
5. **Start next Track 1 decomposition** — pick `financial.rs` (~85K LoC, largest untouched watch module) for a behavior-preserving split PR. — owner: pm-backend

## Blockers

- **PR #4215 / issue #4228** — non-mechanical merge conflict stalling the saved-search tie-timestamp fix (#4217 open). owner: pm-tech-lead
- **Track 3 mobile-native (KMP)** — parked (rescoped-out 2026-12-12). Operator-only infra unblock needed (`dl.google.com` egress or `ppt-bridge` MCP). owner: pm-devops

## Role focus today

- `pm-backend` (rotating role): 5 next-actions around saved-search keyset, board-vote authz, worker lock, sprint-status reconcile, quarantine burn-down.
- `pm-scrum-master` (always-on): sprint synthesis, re-measurement of SSO decomposition, financial.rs decomposition kickoff.

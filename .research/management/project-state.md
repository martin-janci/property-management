# Project State — 2026-12-18

<sub>Last regenerated: 2026-12-18T04:14:05Z by routine · role focus today: pm-integration, pm-scrum-master</sub>

## Exec summary

Delivery sprint (Epics 6/7A/8A/10A/10B/80) closed 2026-11-21. Active sprint is the Hardening & Refactor track: modules-under-watch and the pm-backend quarantine burn-down (147 rows). All 49 stories in `coverage.json` are done, so there is no feature gap backlog — planning falls back to hardening items. The 9 stalled migration-collision PRs are the main delivery drag.

## Sprint progress

- **Sprint:** Hardening & Refactor — Modules Under Watch, release-248 Quarantine Burn-down
- **Epics:** 6/6 done

## Shipped since last run

- 30 PRs merged on dev (#4140–#4178)
- #4145 parallel-review fix sweep — 15 code-review findings landed in one PR (+5837/-1681)
- #4161 pm-security cross-server FK sanitizer policy (closes #4127)
- #4143 pm-data `NOT VALID` FK on `portfolio_trends.metric_name`
- #4167 lease_abstraction refactor (watch-item candidate)
- #4156 SSO cache invalidation on revocation
- #4152 SSO error-detail leak fix
- #4158 fail-safe sync_session on DB-outage
- #4177 /logout token-revoke propagation (no swallow)
- #4172 argon2 params no longer panic (try_new → Result)
- #4174 favorites add-error mapped via db_error helper
- #4155 favorite-alerts HTTP tests
- #4176 i18n Skip Tour string
- #4170 NFC validUntil enforced (fail-closed)
- #4171 lease_abstraction verify_unit_in_org helper extracted
- #4173 reality-server parse_pm_json_response extracted
- #4175 parallel-review-sweep policy (closes #4159)
- #4140 docs re-measure sso/mod.rs (watch counter 2/6 stable)

## What's next — top 5

1. **[high]** Rebase/renumber migrations on stalled PRs #4006/#4018/#4019/#4024/#4025/#4028/#4031 + 2 story-2.5 — owner: pm-scrum-master (dep: pm-data)
2. **[high]** Land 3 in-flight drafts: #4144, #4179, #4180 — owner: pm-scrum-master (dep: pm-backend)
3. **[high]** Document SSO failure-mode matrix (DB-out, cache invalidation, logout revoke) — owner: pm-integration
4. **[high]** Land/close draft #4179 after sso/tests.rs coverage for #4156/#4158/#4152 is confirmed — owner: pm-integration (dep: pm-qa)
5. **[medium]** Split oversized sso/mod.rs + sso/tests.rs (9 touches this window) — owner: pm-scrum-master (dep: pm-tech-lead)

## Blockers

- 9 stalled open PRs (migration-number collisions) — tracked via #4157

## Role focus today

- **pm-scrum-master:** 30 merged, 9 stalled, 3 in-flight drafts, hotspot split needed on sso/mod.rs + tests
- **pm-integration:** SSO failure-mode matrix + FK-sanitizer policy audit + /logout OpenAPI contract + lease_abstraction external-dep audit

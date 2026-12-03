# pm-qa — 2026-12-03

Produced by the research routine's Phase 1.6 (rotating role: pm-qa).

## Summary

Release readiness is **AMBER and trending RED**: dev has two migrations numbered 00252 (build-breaking, #3996), and the big-bang #3794 engine has thin unit coverage — ~13 tests for 2137 lines of `automation_engine.rs`, 7 for `report_generator.rs`, 2 for `routes/reports/schedules.rs`. Sprint test hygiene is otherwise improving: #3991 moved reality-portal inquiry IDOR tests to the gated Postgres suite, #3993 locked in role-gate screen-maps, #3994 flipped mobile biome back to error. Not verified: #3994 CI aftermath; deferred ACC-05 stories (#2555/#2559 in #3992).

## Next actions

1. **Fix the duplicate migration 00252** — renumber the automation-engine or portfolio-trends migration (next free is 00254; 00253 taken). Decide which keeps 00252 by checking which has already applied in deployed DBs. Block any release cut until done. — high, pm-backend / pm-tech-lead.
2. **Add migration-prefix uniqueness check to CI** (`backend.yml` or a script) and a migration-order test that applies all migrations to an empty Postgres. — high, pm-devops.
3. **Write a risk-based test plan for #3794 services** — (a) `automation_engine`: trigger/condition/action evaluation, loop/recursion guards, RLS/tenant isolation, failure+retry; (b) `report_generator`: output format, empty/large datasets; (c) `reports/schedules.rs`: cron validation, RBAC, sibling scope. RBAC/RLS tests exist; gaps are engine internals and the routes' unhappy paths. — high, pm-backend.
4. **Add worker-supervision tests** for report + automation workers (#3996 fire-and-forget). Reuse the #3995 reality-server pattern and the scheduler skip-tick test from #3984. — medium, pm-backend.
5. **Verify the mobile lint-gate flip** (#3994). Confirm `frontend.yml` runs biome for `apps/mobile`, the mobile job is green on dev, no `biome-ignore`/suppression escape hatches; check interaction with the i18n warn→error flip in draft #4003. — medium, pm-frontend.
6. **Decide ACC-05 deferred stories** (#2555/#2559). Either write explicit acceptance criteria with a dated re-entry trigger, or close them; record the untested-AC gaps so the deferral isn't silent. — low, pm-scrum-master.

## Risks

- Duplicate 00252 breaks `sqlx migrate` / CI (migrator rejects duplicate versions). A rename-only fix risks inconsistent envs if one 00252 was already applied. **Mitigation:** check `_sqlx_migrations` in staging/dev; renumber the unapplied file; add the prefix-uniqueness guard. — high/high.
- #3794 engine is untested at its core. Regressions likely to surface only in production. **Mitigation:** follow the risk-based test plan above before enabling for customers. — medium/high.
- Fire-and-forget report/automation workers (#3996) — silent death stops scheduled reports/workflows with no signal. **Mitigation:** supervise like #3995; add a health or metric signal with a test. — medium/high.
- Mobile lint-gate flip (#3994) can block unrelated mobile PRs; draft #4003 i18n flip could compound; Expo dependabot #3446-#3449 may hit new lint errors. — medium/medium.
- Several open drafts (#4002 import-history page-length cap, #4004 feed-import error state) + merged #3998/#3999 change user-visible states. Without loading/error/empty-state tests, new error states can regress; #3987 non-mechanical conflict could drop test changes on hurried resolve. — medium/medium.

## Open questions

- Which 00252 migration has already been applied in any deployed environment?
- Do the #3794 services have tests in `crates/db/tests` or `servers/api-server/tests` beyond the RBAC/RLS/create suites?
- Is the #3794 engine feature-flagged or live for all tenants?
- Did #3994 add any biome suppressions? Is the mobile lint job a required check?
- What are the original acceptance criteria of #2555 and #2559?

## Decisions needed

- Which migration keeps 00252, and is renumbering safe given deployed state? — owner: pm-tech-lead
- Block the next dev→main release until #3996 is resolved, or ship with the workers explicitly flagged off? — owner: pm-tech-lead
- Keep or close the deferred ACC-05 stories? — owner: pm-scrum-master

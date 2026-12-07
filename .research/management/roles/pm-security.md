# pm-security — 2026-12-06

> Rotating run. Last run 2026-11-25 (11 days ago — overdue; no skip).

## Summary

The security-sensitive item of the cycle is **PR #4010** (api-handlers
voice-webhook RLS no release on error) — the RLS connection must
release on **both** panic and `Err` paths or tenant context leaks to
the next pooled borrower. Companion audit on the fire-and-forget
`tokio::spawn` report/automation workers from PR #3794 (tracked by
#3996): each spawn site must open its own RLS-scoped connection and
call `set_local app.current_tenant / app.current_user` before the
first query, else cross-tenant leak surface. The 2 pm-security-owned
quarantine rows (RLS/penetration) remain stale with 74 days to the
2027-02-19 deadline.

## Next actions

- **[high]** Shepherd PR #4010 through merge — security gate. Pair review
  with pm-qa's panic-path assertion test
  (pm-qa-4010-voice-webhook-rls-release-test-2026-12-04). DoD: PR
  merged on `dev`, panic-path assertion test green, no RLS-leak
  regression on the webhook route.
- **[high]** Audit the #3794 fire-and-forget workers for tenant-context
  propagation. DoD: every spawn site documented to open its own
  connection + call `set_local` before first query; any gap filed as a
  follow-up PR. Dependency: pm-scrum-master (worker supervisor landing
  — the supervisor adds visibility that makes the audit tractable).
- **[medium]** Plan the 2 pm-security-owned quarantine rows (RLS /
  penetration coverage) burn-down ahead of the 2027-02-19 shared
  deadline. Prefer FIX+DELETE over bumping `due`. DoD: both rows
  deleted from `.github/quarantine/registry.toml` (or rewritten as a
  smaller boundary assertion if a full revival is not feasible).
  Dependency: pm-qa-quarantine-weekly-slice-plan-2026-12-04.

## Risks

- **RLS release-on-panic missing** — webhook handlers may release the
  RLS connection only on `Err`, not on panic. Mitigation: centralize
  release in a RAII guard / drop impl + panic-path tests. Probability
  medium, impact high.
- **Worker tenant-context leak (#3794)** — fire-and-forget spawns may
  inherit the parent request's connection instead of opening their
  own + calling `set_local`. Mitigation: audit every spawn + jvm-free
  integration test asserting `app.current_tenant` is set. Probability
  medium, impact high.
- **Stale RLS quarantine coverage** — 2 pm-security-owned rows have
  been #[ignore]d since 2026-11-21; the deadline at 2027-02-19 forces
  a decision. Mitigation: FIX+DELETE under the pm-qa weekly slice
  plan. Probability high, impact medium.

## Open questions

- Does the `#4010` test cover the panic path, or only `Err`? (pm-qa to
  confirm in pm-qa-4010-...-2026-12-04.)
- Are the #3794 spawn sites already wrapped in a scoped connection, or
  does a pooled handle leak into the future? (audit pending)
- Which of the 2 pm-security quarantine rows can be fully revived vs.
  rewritten as smaller boundary assertions?

## Decisions needed

- Confirm policy that every webhook (not only voice-webhook) uses a
  RAII guard to release RLS — owner: pm-tech-lead.

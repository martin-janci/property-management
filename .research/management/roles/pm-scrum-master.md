# pm-scrum-master — 2026-12-19

## Summary

The delivery sprint (Epics 6/7A/8A/10A/10B/80 etc.) is closed. The active sprint is the Hardening & Refactor track: modules under watch plus the release-248 quarantine burn-down. In the last 24h, 23 PRs merged, mostly SSO and reality-web hardening, error-propagation fixes and i18n. They map to ad-hoc hardening, not to a tracked sprint item, and the sprint-status counters need a refresh.

## Next actions

1. **[high]** Reconcile sprint-status current_sprint counters: record #4180 (test-secret pollution fix) and the quarantine registry count (147 as of 12-16) against the live registry — owner: pm-backend. DoD: quarantine-burndown-pm-backend row count matches `check-quarantine-age.py --summary`; note added for #4180.
2. **[high]** Continue quarantine burn-down: convert "requires Postgres test DB" `#[ignore]` tests to the gated CI Postgres lane (the pattern used by #4130) and delete their registry rows — owner: pm-backend. DoD: registry row count drops below 147 with CI green; target 0 before the 2027-02-19 due date.
3. **[medium]** Triage #4189 (quarantine-SLA follow-up for the pm-qa worker supervision contract test, from closed PR #4016) and assign an owner and due date — owner: pm-qa. DoD: owner and due date set on #4189, or it is folded into the quarantine registry.
4. **[medium]** Review and land draft code-review PRs #4203-#4206 (mobile-rn i18n, ppt-web-ui compliance prompts, File Dispute discard) — owner: pm-frontend. DoD: each PR is merged or closed with its CI gates green.
5. **[medium]** Schedule a decomposition task for the churn hotspots, keeping `just verify` green with no behaviour change: PortfolioListPage.tsx (#4200 wired it to the API), reality-server saved_search_alerts.rs (#4202), reality-web for-agents/page.tsx — owner: pm-tech-lead. DoD: split tasks are listed under Track 1 watch items, or the hotspots are explicitly accepted as not oversized.
6. **[low]** Open a fresh infra issue for the KMP/AGP dl.google.com egress unblock, with an owner and date, so the parked Track 3 mobile-native items can re-enter a sprint — owner: pm-devops. DoD: open issue exists with owner and date; re-entry trigger from the decision note is referenced.

## Risks

- **[P:medium / I:high]** Quarantine burn-down is slow, with about 147 rows left and a due date of 2027-02-19. The quarantine-age-gate CI would then fail all PRs. Mitigation: burn down in batches through the gated Postgres lane; track the weekly row delta; do not bump `due`.
- **[P:high / I:low]** Merged work (about 23 PRs) is not tied to tracked sprint items, so the sprint counters drift from reality. Mitigation: run a periodic reconcile of the sprint-status counters against merged PRs and the registry.
- **[P:low / I:medium]** Test-secret pollution (fixed by #4180) may recur in other suites and livelock `verify`. Mitigation: add a guard or lint for the shared test-secret pattern.
- **[P:medium / I:low]** Dispatcher-opened draft PRs pile up unreviewed (4 new drafts), and stalled-PR churn recurs (#4157 was one). Mitigation: set a review SLA for draft code-review PRs and run the stalled-PR reconcile on its regular cadence.
- **[P:high / I:medium]** Track 3 mobile-native items stay parked because the egress unblock is operator-only and has no owner or date. Mitigation: pm-devops opens a fresh issue with a date; keep the items rescoped-out until the trigger fires.

## Open questions

- Which item, if any, do the 23 merged PRs count against under current_sprint.workstreams?
- Is the live quarantine registry still at 147 rows after #4180, #4202 and the other merges?
- Who owns #4189, and is it a registry row or a standalone follow-up?
- Is the exact set of 4 draft PRs #4203-#4206 still open, and are their CI gates green?

## Decisions needed

- Decide whether to add a lightweight "ad-hoc hardening / code-review fixes" workstream to current_sprint so merged non-tracked PRs are counted — owner: pm-scrum-master.
- Decide whether to prioritize decomposing PortfolioListPage.tsx and saved_search_alerts.rs now, or accept them as hotspots until the next churn cycle — owner: pm-tech-lead.

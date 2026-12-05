# pm-devops — 2026-12-05

## Summary

Quiet 24-h window — zero application-code merges on `dev`; only `.research/`
dispatcher chores landed. One critical infra item is live: **PR #4006**
(`fix(db): resolve duplicate migration version 00252 + bump yanked
pin-project-lite`) must land to unblock `backend.yml` on `dev`. CI pipeline is
otherwise green (frontend/api-validation/docker/screen-map all passing on
recent runs). Quarantine-age-gate still green: **195 rows remaining** (was 198
on 2026-12-01 → 3 more burned since), **74 days** to the shared 2027-02-19
deadline.

## What moved (infra/CI-adjacent)

- **Nothing merged on dev this window.** `gh api … /commits?since=last_run &
  sha=dev` → 14 commits, all `chore(research): dispatcher …` on `.research/`.
- **Open:** PR #4006 (martin-janci) — same build-break fix as closed PR #4011;
  PR #4011 was superseded on 2026-12-04T04:48:20Z, PR #4006 is the active
  replacement.
- **Open issue #3996** (labels `follow-up`, `from-merged-review`) tracks both
  halves: (a) duplicate 00252 migration — fixed in #4006; (b) fire-and-forget
  `tokio::spawn` workers from #3794 — explicitly deferred.

## Workflows under watch

| Workflow | Signal this run | Note |
|---|---|---|
| `backend.yml` | **red on `dev`** | Duplicate 00252 migration + yanked `pin-project-lite 0.2.17` block the pipeline until #4006 merges |
| `frontend.yml` | green | No frontend PRs merged in window; last green run on push to `dev` |
| `api-validation.yml` | green | No TypeSpec/OpenAPI touches in window |
| `mobile-native.yml` | **status-drift** | Tracking issues #2652 (KMP egress) + #2966 (swagger-ui egress) are **CLOSED**, but `sprint-status.yaml` still carries `mobile-native-backlog: blocked`. Disposition overdue. |
| `screen-map.yml` | green | No `docs/screens/` touches |
| `quarantine-age-gate.yml` | green | 195 rows; 74 days to deadline; burn rate ≈ 3 rows / 10 days (short of trajectory) |
| `research-land.yml` | green | Daily routine commits still landing on `dev` via replay |

## Next actions

1. **[high]** Resolve the mobile-native-backlog disposition drift. Both
   tracking issues (`#2652` KMP AGP egress, `#2966` utoipa-swagger-ui egress)
   are CLOSED on GitHub, but `sprint-status.yaml`'s Track 3 still reads
   `blocked`. Either (a) verify the cloud-runner is actually unblocked and
   claim one of the 4 KMP backlog items (`CreateListingScreen` /
   `InquiriesResponse` / `Ktor HttpTimeout` / `SSO error body`) as a one-shot
   smoke, or (b) reopen the egress issues and amend sprint-status. DoD: one
   KMP backlog item claimed green in cloud dispatcher **or** `sprint-status`
   mobile-native rollup reflects current reality.
2. **[medium]** Burn down the 6 pm-devops-owned quarantine rows in
   `.github/quarantine/registry.toml` (74 days to 2027-02-19). Convert the
   flaky/infra-gated tests to a gated integration-test lane + delete their
   registry rows; prefer FIX+DELETE over bumping `due`. DoD: pm-devops row
   count 6 → 0 or a dated plan filed.
3. **[medium]** Watch `research-land.yml` for silent-drop. Previous risk entry
   `pm-devops-research-land-workflow-silent-break` still applies — each
   `claude/*` session-branch push must replay onto `dev`; monitor the last
   routine-commit SHA per day. DoD: no missed-day gap in routine commits on
   `dev` for 7 consecutive runs.

## Risks

- **`backend.yml` red on `dev` until #4006 lands** (high / high): every
  backend PR on `dev` inherits the red status; no backend merge window until
  the migration rename + `pin-project-lite 0.2.19` bump land. Mitigation: land
  #4006 ASAP; it is a mechanical rename + lockfile bump.
- **Mobile-native disposition drift** (medium / medium): tracking issues
  closed but sprint-status still blocked → either the KMP track is unblocked
  (and we should be shipping) or the issues were closed prematurely (and we
  should reopen). The ambiguity makes "mobile-native" uncheckable and risks
  silent deadline creep as the backlog ages. Mitigation: one disposition
  decision, recorded in the next pm-scrum-master run.
- **Quarantine burn-down trajectory** (medium / high): 195 rows at ~3 rows per
  10 days ⇒ miss of the shared 2027-02-19 deadline by a wide margin. The
  `quarantine-age-gate.yml` becomes a hard-fail cliff when the first row's
  `due` passes. Mitigation: a per-owner weekly quota — pm-backend 190 rows is
  the long pole; pm-devops 6 + pm-security 2 are directly ownable this sprint.

## Open questions

- Was the close of `#2652` and `#2966` a real fix (cloud-runner egress is
  actually unblocked) or housekeeping (issues marked stale while the block
  persists)? The sprint-status flag disagrees with the GitHub issue state —
  which source is right?

## Decisions needed

- **Mobile-native KMP track disposition** — owner: pm-devops (with
  pm-tech-lead). Pick one: (a) declare track unblocked and claim one KMP
  backlog item as a smoke, or (b) reopen #2652/#2966 with evidence and amend
  sprint-status.

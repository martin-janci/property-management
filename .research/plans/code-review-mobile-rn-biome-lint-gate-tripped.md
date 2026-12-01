# code-review-mobile-rn-biome-lint-gate-tripped

**Vector:** test-gap
**Score:** 3
**Source:** rotating-expert-review 2026-12-01 mobile-rn (tester)
**Confidence:** high

## Hypothesis
The mobile app's dated biome-lint flip-back deadline is 2026-12-01 — i.e. today.
`frontend/apps/mobile/biome-lint-gate.test.ts:41` sets `FLIP_BACK_DEADLINE = '2026-12-01'`
and `pastDeadline()` uses `Date.now() >= Date.parse(…T00:00:00Z)`, so the
enforcement branch at lines 83–108 is now live. Neither `biome.json` nor
`biome-plugins/no-hardcoded-strings.grit` has been flipped from `"warn"` to
`"error"`, so `pnpm --filter mobile test` will throw
`Mobile lint flip-back is overdue (deadline 2026-12-01, issue #3584)` — CI
is now red on `dev`. The smallest viable change is to flip the three `"warn"`
sites to `"error"` AND resolve any surfaced lint errors; if a backlog of
legitimate violations makes that impractical today, extend `FLIP_BACK_DEADLINE`
with a justification recorded on issue #3584.

## Evidence
- `frontend/apps/mobile/biome-lint-gate.test.ts:41` — `FLIP_BACK_DEADLINE = '2026-12-01'`; `pastDeadline()` at :57-58 is now true.
- `frontend/apps/mobile/biome.json:7-10` — `useHookAtTopLevel` and `useExhaustiveDependencies` both still `"warn"` (verified on disk).
- `frontend/apps/mobile/biome-plugins/no-hardcoded-strings.grit:19,24` — both `register_diagnostic(..., severity="warn")` call sites (verified on disk).
- `frontend/apps/mobile/biome-lint-gate.test.ts:103-106` — throws "Mobile lint flip-back is overdue (deadline 2026-12-01, issue #3584)" with instructions.
- Issue reference: https://github.com/martin-janci/property-management/issues/3584

## Files
- `frontend/apps/mobile/biome.json`
- `frontend/apps/mobile/biome-plugins/no-hardcoded-strings.grit`
- `frontend/apps/mobile/biome-lint-gate.test.ts`

## Dependencies
<!-- none — self-contained config flip. -->

## Required capabilities
- [x] C1 — Systematic debugging (lint rules may uncover real violations)
- [ ] C2 — Seed data
- [ ] C3 — Dev instance running
- [ ] C4 — Browser (not needed — lint + jest only)
- [ ] C5 — ADB device
- [x] C6 — Verification before completion
- [ ] C7 — Code-review reception

**Execution mode (auto-derived):**

Mode: cloud-ok

## Repro steps
1. From the repo root: `cd frontend && pnpm --filter mobile test -- biome-lint-gate.test.ts`.
2. Expected (before fix): the "promotes the relaxed rules back to 'error'" test fails with the overdue message quoted above; the related suite asserting `register_diagnostic` severities also fails.
3. Expected (after fix): `pnpm --filter mobile test` green; `pnpm --filter mobile lint` green (no regressions in app code).

## Suggested approach
1. Read `frontend/apps/mobile/CLAUDE.md` §"Flip-back: tracked, not a prose TODO (issue #3584)" to confirm the intended end state.
2. In `frontend/apps/mobile/biome.json`, change the two `"warn"` values under `linter.rules.correctness` to `"error"`:
   - `useHookAtTopLevel: "error"`
   - `useExhaustiveDependencies: "error"`
3. In `frontend/apps/mobile/biome-plugins/no-hardcoded-strings.grit`, change both `register_diagnostic(..., severity="warn")` call sites (lines 19 and 24) to `severity="error"`.
4. Run `pnpm --filter mobile lint`. If it surfaces legitimate violations, fix them — do not skip, disable, or `// biome-ignore` broadly. For hardcoded-string hits, route the literal through `t('…')` and add the new key to all locale JSON files (en/cs/de/hu/pl/sk) with a placeholder translation (English fallback is fine for cs/de/hu/pl/sk if no reviewer-ready translation is at hand — surface as a TODO on issue #3584).
5. Run `pnpm --filter mobile test` — the `biome-lint-gate.test.ts` suite must now pass without hitting the "overdue" branch (`pastDeadline() === true` is still true, so the enforcement branch runs and asserts `"error"` severity everywhere).
6. If step 4's backlog is bigger than fits in this PR's budget, instead edit `FLIP_BACK_DEADLINE` to a near-future date (≤14 days) and add a one-line justification referencing issue #3584 — but prefer flipping if it's tractable.
7. `just verify` before pushing.

## Alternatives considered
- **Mass `// biome-ignore` any surfaced violations** — rejected because it silences the gate that this whole mechanism exists to enforce; we'd be back where we started with no tripwire.
- **Extend `FLIP_BACK_DEADLINE` indefinitely** — rejected because a 365-day extension renders the tripwire meaningless; a short extension (≤14d) with a recorded justification is acceptable as a stopgap, but the goal is the flip.

## Root-cause trace
N/A — test-gap doesn't need backward tracing. (The tripwire is working correctly; what's missing is the scheduled follow-through.)

## Test plan
- [ ] `frontend/apps/mobile/biome-lint-gate.test.ts` suite passes entirely (both the "overdue" branch and the severity assertions).
- [ ] `pnpm --filter mobile lint` is green on the whole mobile app (no new `error`-severity hits).
- [ ] `pnpm --filter mobile test` is green.
- [ ] CI's `frontend.yml` turns green on the PR.
- [ ] Verify command: `cd frontend && pnpm --filter mobile test && pnpm --filter mobile lint`.

## Out of scope
- Rewriting the `no-hardcoded-strings.grit` ruleset — scope is severity flip only.
- Localizing the entire MoreMenu label set (tracked separately as `code-review-mobile-rn-moremenu-hardcoded-labels` if/when that signal re-fires; the finding was captured in today's run but not promoted to a plan).
- Touching `frontend/apps/mobile/CLAUDE.md` rules; only update the issue #3584 status line.

## After-merge
- Move this file to `plans/_archive/code-review-mobile-rn-biome-lint-gate-tripped.md`
- Mark the matching `backlog.json` row as `status: "done"`
- Close (or comment on) GitHub issue #3584 with the landing PR number.

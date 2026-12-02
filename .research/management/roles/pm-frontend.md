# pm-frontend — 2026-12-02

## Summary

Frontend is in a maintenance and hygiene phase: the delivery sprint is closed and the hardening sprint has no frontend workstream, so frontend work is small i18n and lint fixes (#3982, #3983, #3994, #3993). The open pm-frontend action (promote drafts #3714 and #3715) is on retry 1 after a failed first attempt, #3985 is a very large unreviewed batch, and the stalled vitest 4→5 dependabot PR #3447 touches all four web apps.

State per app:
- **ppt-web** — only i18n + JSDoc fixes merged (#3982, #3983).
- **admin-web, reality-web** — no recent activity in this run's data; treat as unknown this cycle.
- **mobile RN** — #3994 open to flip biome lint gate back to error; four dependabot Expo bumps (#3446, #3447 vitest, #3448, #3449) idle 19 days.

GraphQL was blocked in this subagent, so PR states for #3714 / #3715 are unverified.

## Next actions

- [high] Promote or close drafts #3714 (ppt-web date/number locale formatters) and #3715 (native confirm dialogs); close the retry-1 action — dependency: none
- [high] Triage dependabot #3447 (vitest 4→5) against ^4.1.11 pins across ppt-web / admin-web / reality-web / accounting-web: CI, vitest.config, coverage + jsdom/RTL peer compat; merge or defer with a note — dependency: pm-devops
- [medium] Review #3985 (54 fixes across 30 reviews) frontend slice; request split or FE-only checklist (i18n parity + screen-map impact). Merge #3994 and #3993 once CI green; batch-merge Expo patch bumps #3446/#3448/#3449 after mobile typecheck + jest — dependency: pm-tech-lead

## Risks

- **vitest 4→5 major bump** untested across 4 apps. Breaks config/mocks/coverage/jsdom; CI gates every PR; bad merge blocks all FE work (medium / high) — mitigation: dedicated PR with 4-app CI matrix; keep pin until migration notes checked; do not auto-merge.
- **i18n drift** — the Czech toast fix (#3983) shows Slovak/English strings leaking into cs.json. #3985 may add new keys without cs/de/en parity (medium / medium) — mitigation: generalize registryRulesToastI18n.test.ts into a per-locale key-parity test; audit #3985.
- **Screen-map drift** — #3993 reconciles financial maps with #3966 role-gate change; #3985 may change routes/roles again without map updates (medium / medium) — mitigation: merge #3993; run /screens validate in CI gate; require map updates in PRs touching route or role gates.
- **#3985 size** — 54 fixes in one batch is hard to review; regressions in frontend flows (error/loading states) could go unnoticed (medium / high) — mitigation: split by area or assign per-area reviewers; FE CI + manual smoke on touched screens.
- **Stale drafts #3714 / #3715** — failed first attempt + retry suggest they may conflict with newer ppt-web changes; locale formatters and confirm dialogs affect many screens (medium / medium) — mitigation: rebase on dev, close if superseded.

## Open questions

- Are #3714 and #3715 still open drafts or superseded? GraphQL blocked — unverified.
- Does vitest 5 fit Vite 7 + jsdom setup? Migration notes + PR CI result not checked.
- Which frontend files does #3985 touch? Does it add i18n keys or change role gates?
- Is there any frontend or mobile RN item in the hardening sprint, or is frontend purely reactive this sprint?

## Decisions needed

- Merge, defer, or pin vitest 4→5 major bump (#3447) given 4-app blast radius — owner: pm-tech-lead
- Whether to require #3985 split into smaller PRs before frontend review — owner: pm-tech-lead

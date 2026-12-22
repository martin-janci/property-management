# pm-frontend — 2026-12-22

## Summary

Yellow: the active sprint (hardening/refactor) has no frontend or mobile stories, and both current mobile PRs on `useOfflineSupport.ts` are not mergeable as they stand (#4249 is a draft with changes requested; #4245 is approved in review comments with green CI but has merge conflicts). Message key parity is clean (reality-web identical across 6 locales; ppt-web has no missing keys and its extras are plural forms); this checked key presence only, and did not review the merged PR diffs.

## Next actions

- [high] Fix #4249 before marking ready: in `apps/mobile/src/screens/faults/ReportFaultScreen.tsx` handle a rejected `queueForLater` with a user-facing alert on both the offline path (line 381) and the request-failure fallback (line 402), and add a screen test
- [high] Rebase #4245 onto dev and resolve `useOfflineSupport.ts` conflicts, keeping the serialized enqueue from #4246
- [medium] Land #4245 and #4249 one after the other, rebasing and re-running CI on the second
- [low] Triage stacked PRs #3262 (budgets wiring) and #3272 (lease and meters UI): both conflict and target non-dev `claude/*` branches — retarget or close
- [low] Re-check coverage.json screen refs still marked partial/in-progress (onboarding-tour, accessibility-settings, privacy-settings, disputes, reports, upload-document)

## Risks

- If #4249 merges as-is, a persistent storage failure makes an offline fault report fail with an unhandled rejection and no alert (confirmed by reading screen code + PR review; not run) (probability: low, impact: high)
- Conflict resolution on #4245 could undo the serialized enqueue or break cascade-drop logic, losing queued offline data (probability: medium, impact: high)
- Frontend hardening churn (i18n, logging, error branches) has no sprint story or definition of done, so remaining work is not tracked (probability: medium, impact: low)

## Open questions

- Should offline fault reports with photos keep dropping the attachments (current behavior, with a warning), or is queued photo upload wanted later?
- Are #3262 and #3272 still wanted, given their base branches are not dev?

## Decisions needed

- Whether frontend/mobile hardening stays outside the sprint counters or gets its own tracked workstream — owner: pm-scrum-master
- Keep or close the stale stacked UI PRs #3262 and #3272 — owner: pm-tech-lead

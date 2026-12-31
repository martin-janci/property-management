# pm-scrum-master — 2026-12-31

## Summary

52 PRs merged in the 3-day window, but no sprint counter moved in `sprint-status.yaml` (Track 1 2/6, Track 2 62/201 recorded — live registry at 136, Track 3 rescoped-out). The SSO seam work landed (PKCE helpers, token-cache TTL, outage retryable, error sanitize, PM-account link) but the SSO watch module stays in-progress; the biggest delivery threat is the quarantine deadline.

## Next actions

1. **[high]** pm-backend: resume release-248 quarantine burn-down with a gated Postgres lane batch of 20 rows; reconcile counter to live registry (62 recorded vs 136 live).
2. **[high]** pm-tech-lead: ratify the watch-module graduation rule (proposed: <800 LoC, characterization tests, 14 days without churn), then assess the SSO module against it.
3. **[medium]** pm-security: verify and fix `code-review-api-handlers-residency-chain-valid-failopen` — check it is not already covered by #4307.
4. **[low]** pm-devops: fix #4349 (wrapped force-push bypasses branch-guard); close or rebase the stalled CI-unblock PRs #4025/#4028/#4031.

## Risks

- **High/High:** Quarantine burn-down misses 2027-02-19 (136 rows open, 50 days left, 19 rows/week needed).
- **Medium/Medium:** Dispatcher 2026-12-31 02:37 reports 6 claimed, 6 failed — cause not checked.
- **High/Medium:** Code-review findings crowd out sprint tracks — 52 PRs merged, 0 counter movement.
- **Medium/Medium:** Dispatcher-promoted web + mobile-RN findings owned by pm-backend, which also owns all 136 quarantine rows.

## Open questions

- Which PRs account for live registry at 136 vs 2026-12-28 state of 139? Shallow clone prevents attribution.
- Does server-side branch protection on main block force-pushes? If not, raise #4349 to medium/high.
- Are #4025/#4028/#4031 superseded? Only one 00252 migration exists now; advisory fixes not verified.

## Decisions needed

- Ratify watch-module graduation rule — owner: pm-tech-lead.
- Quarantine deadline: commit capacity to 19 rows/week or plan an extension — owner: pm-tech-lead with pm-backend.

## Shipped since last run

- No story, epic, or watch module moved to done.
- SSO: #4297, #4339, #4342, #4331, #4328, #4345.
- Auth / Security / Integrity: #4341, #4307, #4305, #4303, #4310, #4302.
- Dead code: #4309, #4299.
- Tooling: #4343, #4308.

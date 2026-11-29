# pm-integration — 2026-11-29

## Summary

Checked #3900 in code: `install.rs` has `resolve_webhook_base_url`, and `create_portal_connection` returns 500 CONFIG_ERROR when `API_BASE_URL` is unset or empty. The deploy-server `blue_green.rs` also sets `API_BASE_URL`. Did not open diffs for #3925, #3896, #3907, #3911, and sprint-status `current_sprint` block wasn't read — those need verification, and the CLAUDE.md-level docs still don't list `API_BASE_URL` as required.

## Next actions

- **high** — Add `API_BASE_URL` to `backend/CLAUDE.md` env table and `backend/.env.example` as required for portal-connection creation, noting fail-closed 500 CONFIG_ERROR. (depends on pm-devops)
- **medium** — Update the OpenAPI annotation on `create_portal_connection` and regenerate clients; CONFIG_ERROR body description currently generic. (depends on pm-frontend)
- **medium** — Confirm PM API client in reality-server has explicit timeouts and retries; #3907 graceful-fail path returns a defined status (503) rather than panicking or going silent. (depends on pm-backend)
- **medium** — Check #3896 sanitized `/readiness` response still gives ops enough signal (detail to logs/metrics, probe contract unchanged for k8s/LB). (depends on pm-devops)
- **high** — Verify #3925 voice OAuth `redirect_uri` uses exact-match allow-list; fallback is a registered URI, never request-supplied. (depends on pm-security)
- **low** — Verify #3911 nil-id notification-group retention and cohort-metric fix; check for wire-contract changes or backfill needs. (depends on pm-backend)

## Risks

- **medium × high** — Environments where `API_BASE_URL` is unset will now get 500s on portal-connection creation.
- **medium × high** — Portal connections created before #3900 may hold webhook URLs on the placeholder domain; inbound webhooks silently fail or are exposed to a third party.
- **medium × medium** — Two webhook secret families (`PORTAL_WEBHOOK_SECRET` vs per-portal) with different replay protection are easy to confuse.
- **medium × medium** — Reality→PM dependency hardened (#3896, #3907) but no end-to-end contract evidenced; timeout/retry and internal API versioning unconfirmed.
- **low × medium** — 33 small code-review PRs with only one real fix — integration-surface fixes landing without matching contract docs / generated client updates; drift risk.

## Open questions

- Is `API_BASE_URL` set in every deployed environment, and who owns that config?
- Do any existing `portal_connection` rows hold webhook URLs on the old placeholder domain?
- What are the PM API client's timeout/retry policy in reality-server, and what status does it return when client build fails (#3907)?
- What does the #3925 voice OAuth fallback redirect URI resolve to, and is it checked against registered redirect URIs?
- What is the planned EOL date for legacy body-only signatures on per-portal webhooks?

## Decisions needed

- Make `API_BASE_URL` a required startup variable (fail at boot) instead of per-request — owner: pm-devops / pm-backend
- Set a deprecation deadline for body-only webhook signatures on per-portal receivers — owner: pm-security
- Decide whether to re-issue and rotate existing portal connections created before #3900 — owner: pm-tech-lead

_Role run as part of daily rotation. Previous run: 2026-11-19._

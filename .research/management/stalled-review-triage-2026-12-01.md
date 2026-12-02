# Stalled-review triage — PR #2555 & #2559 (ACC-05 trio)

**Date:** 2026-12-01
**Owner:** pm-scrum-master
**Trigger:** two reviews stalled ~125 days (created 2026-07-28, last touched 2026-07-30).
**Decision:** **DEFER both** — keep open, do not merge, do not close. Rebase + re-review required before merge.

## PRs in scope

| PR | Title (UC) | Age | CI @ head | Mergeable | Reviews |
|----|-----------|-----|-----------|-----------|---------|
| [#2555](https://github.com/martin-janci/property-management/pull/2555) | feat(acc): wire sent/cancelled invoice lifecycle (UC-ACC-05.17) | ~125d | green (stale sha) | `dirty` / not rebaseable | COMMENTED only (no approval) |
| [#2559](https://github.com/martin-janci/property-management/pull/2559) | feat(acc): PAY by square payment QR endpoint (UC-ACC-05.8) | ~125d | green (stale sha) | `dirty` / not rebaseable | COMMENTED only (no approval) |

Both authored by `martin-janci`; Copilot review was quota-blocked, so the only
substantive review on each is the author's own self-review (`COMMENTED`,
self-approval is disabled). These were designed as a "trio" that merges together
with the invoice-PDF PR; that third PR is no longer open.

## Why defer (not merge)

Unattended run, nobody watching — the conservative gate for self-merging is
*approved + green + trivial*. Neither PR clears it:

1. **Not approved.** Only `COMMENTED` reviews exist; no independent `APPROVED`.
   #2555 is self-reviewed "approve in spirit"; #2559 carries an unresolved
   author-flagged **should-fix**.
2. **Conflicted with `dev`.** Both are `mergeable_state: dirty` and
   `rebaseable: false` — 125 days of drift; GitHub cannot auto-rebase. A human
   must resolve conflicts (likely sqlx offline data, migrations, route wiring).
3. **Stale green CI.** The green checks are pinned to the 2026-07-30 head SHA;
   they say nothing about the current `dev`. CI must re-run post-rebase.
4. **Open cross-PR correctness concern (#2559).** `get_invoice_qr` has no
   lifecycle-status guard. Once #2555 lands `cancelled`, the QR endpoint would
   emit a live PAY-by-square / SPAYD payload inviting payment on a *voided* (and
   on a `draft`) invoice. Payload generation must be gated on
   `status IN (issued, sent, overdue)` before #2559 merges.

## Why defer (not close)

The work is substantive and well-tested (encoder round-trips against an
independent upstream impl; guard-in-the-UPDATE concurrency discipline on the
lifecycle PR). Closing would discard valuable, nearly-landable work. These remain
real UC-ACC-05 backlog items (05.8, 05.17).

## Required actions to un-defer (hand-off checklist)

- [ ] #2555: rebase onto `dev`, resolve conflicts, push, let CI re-run, obtain an
      independent approval, then merge **first** (introduces `cancelled`).
- [ ] #2559: rebase onto `dev`; **add the status guard** to `get_invoice_qr`
      (`status IN (issued, sent, overdue)` → else `{ pay_by_square: null, spayd: null }`);
      push, CI re-run, independent approval, then merge **after** #2555.
- [ ] Re-confirm the invoice-PDF sibling PR's state (the former third of the trio)
      before closing out UC-ACC-05.

Defer notices posted to both PRs on 2026-12-01.

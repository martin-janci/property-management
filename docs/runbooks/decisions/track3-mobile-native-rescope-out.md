# Decision: Re-scope Track 3 (mobile-native / KMP backlog) out of the current hardening sprint

| Status | Accepted |
| --- | --- |
| Date | 2026-12-12 |
| Area | Delivery / Process / DevOps |
| Owners | pm-scrum-master (re-scope decision); pm-devops (owns the operator-only egress unblock that gates Track 3 re-entry) |
| Affected PRs / issues | #2652 (KMP / AGP `dl.google.com` egress — **closed**), #2966 (backend swagger-ui egress — **closed**, backend-only), #2655 (claim-time skip gate that "resolved" #2652 via Option 3) |
| Affected files (this change) | `docs/runbooks/decisions/track3-mobile-native-rescope-out.md` (this note), `_bmad-output/implementation-artifacts/sprint-status.yaml` (sprint goal + workstream status reconciliation) |

## Context

The current hardening sprint (reset 2026-11-21, pm-scrum-master) was framed around
**three** tracks: (1) modules under watch, (2) release-248 quarantine burn-down, and
(3) the mobile-native (KMP) backlog. Track 3's four items
(`mobile-native-create-listing-screen`, `mobile-native-inquiries-response-contract`,
`mobile-native-ktor-http-timeout`, `mobile-native-sso-error-body`) were marked
`blocked` on day one "until cloud-runner builds are unblocked (#2652, #2966)".

As of this decision the track has sat `blocked` for **21 days** with no concrete
unblock plan — no owner, no date, no open tracking issue. A review of the two cited
blockers shows the sprint-status citation is both **stale and partly wrong**:

- **#2652 — KMP / AGP `dl.google.com` egress 403.** This is the *real* mobile-native
  blocker, and it is **closed** (2026-08-04). It was closed via **Option 3 only** —
  PR #2655 taught the dispatcher to *skip* `mobile-native/`/KMP tasks at claim time
  (`.research/mobile-native-gate.sh`), stopping the claim-waste. The two options that
  would *actually* let KMP work verify and land — **Option 1** (whitelist
  `dl.google.com:443` on the cloud-runner egress proxy) and **Option 2** (connect the
  `ppt-bridge` MCP in dispatcher sessions so KMP verifies against a remote dev-stack) —
  **were never done and are operator-only infra changes**. The issue's own
  2026-09-04 status comment confirms KMP work still cannot build or land in the cloud
  runner. So the underlying block is live even though the issue is closed.
- **#2966 — api-server verify gate swagger-ui egress.** This is a **backend** issue,
  **not** a mobile-native blocker, and it is **closed** (resolved by pinning
  `utoipa-swagger-ui` with the `vendored` feature so the build script never fetches
  the Swagger-UI bundle at build time — see
  `docs/runbooks/decisions/jwt-aud-iss-and-dependabot-major-sequencing.md`, item 0).
  Citing it as a Track 3 (mobile-native) blocker is a factual error carried forward
  from the 2026-11-21 reset.

Net: Track 3 is gated on an **operator-only infra change that no in-repo PR can
satisfy**, there is no open issue tracking it, and the task to make this call
("rescope out, or assign a concrete pm-devops owner+date") has itself been
outstanding for 19 days.

## Decision

**Re-scope Track 3 (mobile-native / KMP backlog) OUT of the current sprint.** The
active hardening sprint is now a **two-track** sprint: (1) modules under watch and
(2) release-248 quarantine burn-down.

The alternative offered by the task — assign a concrete pm-devops **owner + date**
for the #2652 cloud-runner egress unblock — is **not** a decision the scrum-master
role can land here: the unblock is an operator-only infra/egress change (whitelist a
host on the proxy, or wire an MCP into dispatcher sessions), outside any in-repo PR,
and no such commitment has been made in 21 days. Manufacturing a date without a real
owner behind it would be fiction. Re-scoping the track out is the honest action fully
within scrum-master authority, and it stops the sprint goal from carrying a
structurally-unachievable track.

Specifically:

1. The four KMP items are **parked, not dropped** — they stay enumerated in
   `sprint-status.yaml` under a `rescoped-out` workstream with a pointer to this
   note, and the dispatcher already parks them at claim time via
   `.research/mobile-native-gate.sh` (working as designed — no claim/implementer
   slot is burned on them).
2. The sprint goal and name are reconciled to two tracks.
3. The stale/incorrect blocker citation is corrected: #2966 is a resolved **backend**
   issue and is removed from the mobile-native blocker reference; the live block is
   #2652's never-done Option 1/2.

## Re-entry trigger (deterministic)

Track 3 returns to an **active** sprint — and the four items flip `rescoped-out` →
`ready-for-dev` — when **either** of these operator-only changes actually lands:

- **(a)** `dl.google.com:443` egress is whitelisted for the cloud runner (Option 1
  of #2652), so `./gradlew` can resolve AGP; **or**
- **(b)** the `ppt-bridge` MCP is connected in dispatcher sessions so KMP tasks
  verify against a remote dev-stack (mefistos/hetzner) (Option 2 of #2652).

On either event, remove the Phase 3 `MOBILE_NATIVE_GATED` claim exclusion (added by
PR #2655) to re-enable KMP claiming, and un-park the four items.

## Hand-off to pm-devops

This note does **not** reopen #2652 (its Option-3 resolution is genuinely complete).
The egress unblock is now **ownerless with no tracking issue**, which is the root
cause of the 21-day drift. pm-devops owns opening a **fresh, OPEN infra issue** for
the Option 1/2 cloud-runner egress unblock and attaching an owner + date to *that*
issue. Until it lands, Track 3 stays parked and out of the sprint by this decision.

## Consequences

- The sprint goal is now achievable and honest (two live tracks, both in-progress).
- No work is lost: the four KMP items remain enumerated and the gate keeps them from
  burning dispatcher claims.
- A human running the KMP build **off** the cloud runner (local/CI with
  `dl.google.com` reachable, `androidTest`/real-device path) is **not** blocked by
  this decision — this only re-scopes the cloud-dispatcher sprint, not the work
  itself.
- The next sprint reset should start from two tracks and only re-admit Track 3 once
  the re-entry trigger above fires.

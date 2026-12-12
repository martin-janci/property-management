# Track 1 Re-Scope — Churn Hotspots vs. Modules-Under-Watch — 2026-12-12

Owner role: `pm-tech-lead` · Priority: medium
Status: **decision** — resolves `DN-2026-12-09-g` and the two matching
`pm-tech-lead` risk/decision items (see *Provenance* below).

This note re-scopes **Track 1 (modules-under-watch)** against the current
14-day churn window. The research dispatcher flagged five backend churn
hotspots that only *partially* overlap the six-module watch list, and asked
whether to (a) extend the watch list, (b) open a **Track 1b** for the
non-watch hotspots, or (c) explicitly accept the churn. This note decides.

It is a planning artifact only — no runtime code changes accompany it, and
backlog state under `.research/**` is intentionally left untouched.

## What Track 1 is for (the scoping test)

Track 1 is **not** a generic "hot file" list. Per the 2026-11-21 sprint
reset (`sprint-status.yaml` → `current_sprint.workstreams.modules-under-watch`)
it is an **oversized-module decomposition** track: *"refactor the new
oversized / high-churn modules under watch … split by domain seam"*, seeded
from `docs/repo-map.md` "Largest route files" plus a live tree scan. Its
**Definition of Done is a decomposition** — a god-file split along a domain
seam with tests kept green (`just verify`), behavior-preserving.

That DoD is the scoping test: a file belongs on Track 1 **only if the right
remedy for its churn is decomposition**. Decomposition only helps when the
churn cost is *structural editing friction* — a multi-thousand-LoC god-file
that every change has to append to and re-read. The six seed modules are all
~2.2k–2.8k LoC (≈79–103 KB). That is the oversize bar.

Churn with any *other* cause — feature-velocity on a module still being built
out, correctness/security hardening sweeps, or fan-out from a small central
dependency — is **not** fixed by splitting the file, so it does not belong on
Track 1. (The behaviorally-risky subset of that churn is a *characterization-
test* candidate instead — see the 2026-11-20 churn-hotspot triage for that
framework. It is a different track, not Track 1.)

## The five flagged hotspots (real paths + scoping test applied)

The dispatcher's shorthand labels are resolved to real paths below. Churn
figures are the dispatcher's 14-day change counts; LoC is current on `dev`.

| # | Real path | Churn | LoC | Oversize? | On watch list? | Churn cause (git, 14d) |
|---|-----------|------:|----:|-----------|----------------|------------------------|
| 1 | `backend/crates/common/src/tasks.rs` | 366 | 366 | **No** | No | Background-worker supervision hardening (#3961) |
| 2 | `backend/servers/api-server/src/routes/financial.rs` | 243 | 2669 | **Yes** | **Yes (#3, in-progress)** | Report-gen + gap-audit building filter (#3794, #3962) |
| 3 | `backend/servers/api-server/src/routes/automation.rs` | 204 | 760 | Borderline (no) | No | New report/workflow automation engine (#3794) |
| 4 | `backend/crates/db/src/repositories/person_month_submissions.rs` | 178 | 178 | **No** | No | New UC-10 feature (migrations 00250/00251, #3775) |
| 5 | `backend/crates/db/src/repositories/membership.rs` | 173 | 348 | **No** | No | 30-expert security/correctness fix sweep (#3985) |

Label corrections the dispatcher should carry forward: `common/tasks.rs` is
**`crates/common/src/tasks.rs`** (a shared crate, not an api-server route);
`person_month_submissions.rs` and `membership.rs` are **`crates/db/src/repositories/`**
files. Only one of the five — `financial.rs` — clears the oversize bar, and
it is **already** watch module #3.

## Decision

**(c) + status-quo Track 1. Do NOT extend the watch list; do NOT open a
Track 1b.**

1. **Track 1 stays scoped to oversize decomposition** — the six seed modules,
   unchanged. `financial.rs` (hotspot #2) is the only current churn hotspot
   that is also a watch module, and that overlap is *working as intended*: it
   is a genuine 2.7k-LoC god-route that is both oversized and the hottest-
   churning watch module. **Prioritize `watch-api-server-routes-financial`
   as the next decomposition** after the two shipped (`reports`, `vote`) —
   its live feature churn (#3794, #3962) is exactly the editing friction the
   split removes. This is the one concrete sequencing change.

2. **The other four hotspots are accepted churn, not structural debt.** None
   clears the oversize bar (366 / 760 / 178 / 348 LoC vs. the ~2.2k+ seed
   bar), so decomposition is the wrong tool and they do not meet the Track 1
   DoD. Their churn is explained and *expected*:
   - `crates/common/src/tasks.rs` (366 LoC) — a small, central scheduling
     util; its churn is **fan-out** from being a shared dependency (the
     window's one touch was the worker-supervision hardening #3961), not
     structural oversize. Splitting a 366-LoC util would add indirection, not
     remove friction.
   - `automation.rs` (760 LoC) — churn is **feature-velocity**: the workflow-
     automation engine (#3794) is still being built out. Expect it to settle
     once the engine stabilizes. It is the only borderline file; see the
     re-evaluation trigger below.
   - `person_month_submissions.rs` (178 LoC) — brand-new UC-10 surface
     (migrations 00250/00251, #3775); new-feature churn by construction.
   - `membership.rs` (348 LoC) — churn is a one-off **hardening sweep**
     (#3985), not recurring structural editing.

3. **No Track 1b.** A parallel track for non-oversize hotspots would blur
   Track 1's single, measurable DoD (modules decomposed) and create a lane
   with no exit criterion — "accept the churn" is a disposition, not a
   workstream. The behaviorally-risky slice of this churn, if any surfaces, is
   routed to the existing **characterization-test** framework
   (2026-11-20 triage), owned per-module by pm-backend — not to a new track.

## Re-evaluation triggers (when to revisit)

Add a file to Track 1 on a *later* cycle only if it crosses the structural bar:

- **`automation.rs` → add to Track 1** if it crosses ~1.5k LoC **and** keeps
  churning after the #3794 automation engine lands (i.e. churn that is no
  longer feature-build-out). Watch it one more cycle; do not add yet.
- Any accepted-churn file that develops a **behaviorally-risky, untested**
  branch → open a **characterization-test** item (not a Track 1 item) per the
  2026-11-20 triage.
- The watch list itself remains seeded from oversize, not churn; re-seed from
  `docs/repo-map.md` "Largest route files" when a *new* file crosses the
  oversize bar, regardless of churn.

## Net effect on counters

**None.** `modules-under-watch` stays **2/6** (`reports`, `vote` done;
`sso`, `financial`, `lease`, `llm_document` remain). This note changes only
*sequencing* (financial.rs is now the explicit next decomposition target) and
*disposition* (the four non-oversize hotspots are documented-and-accepted),
which is exactly the DoD asked of `pm-tech-lead`: *"the `tasks.rs` churn cause
is documented or added to the watch list"* — documented here, not added.

## Provenance

- `.research/management/decisions.md` → **`DN-2026-12-09-g`**: *"Extend or
  reshape the modules-under-watch list to cover current churn hotspots
  (`common/tasks.rs` 366, `financial.rs` 243, `automation.rs` 204), or
  explicitly accept the churn."* — resolved here (accept + document).
- `.research/management/roles/pm-tech-lead.md` → action item 5 (sequence the
  4 remaining decompositions; document the `tasks.rs` churn cause) and the
  matching risk *"High-churn hotspots … largely outside the 6 watch modules …
  Either add them to Track 1 or document why the churn is expected."*
- Sibling triage notes: [`2026-11-20-churn-hotspot-triage.md`](2026-11-20-churn-hotspot-triage.md)
  (refactor-vs-characterization framework),
  [`2026-11-25-watch-module-decomposition.md`](2026-11-25-watch-module-decomposition.md)
  (the per-module seam plan for Track 1).

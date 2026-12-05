---
name: ppt-pr-merge
description: Land a green, approved PR. Verify preconditions (CI green, approved, no unresolved threads, not draft), auto-resolve mechanical merge conflicts against the base branch (sqlx offline data, Cargo.lock, generated openapi/api-client, lockfiles), then squash-merge via `mcp__github__merge_pull_request` (MCP-primary; `gh pr merge` is 403'd in cloud). Stops and surfaces if real code conflicts or stale CI.
when_to_use: A PR is in `review` state, has reviewer approval, CI is green, and you're ready to merge. Typically called by the ppt-research-dispatcher Phase 5.5 after the per-PR reviewer in Phase 5 returns `verdict=approve`, or hand-invoked as "merge PR #N".
mode: both
capabilities: [C6]
tags: [workflow, merge, ci]
---

# PPT PR Merge

The terminal step of the implementer pipeline. Sister skill of `ppt-pr-create`
(opens) and `ppt-pr-followup` (drives review/CI loop). This skill closes out
the loop by getting a green, approved PR actually merged.

## GitHub I/O (MCP-primary — READ FIRST; gh/GraphQL are 403'd in cloud)

In the cloud runner the git transport and `gh` CLI go through a proxy that
**HTTP-403s `gh pr merge`, `gh pr ready`, and `gh api graphql`**. Every GitHub
*network* operation in this skill MUST go through the matching `mcp__github__*`
tool FIRST; the `gh …` / GraphQL forms below are documented fallbacks for a
local shell where no MCP tool is wired. This mirrors the dispatcher-prompt
"GitHub I/O contract". Translate at call time:

| Inline `gh` / GraphQL form in a step | Use instead (MCP-primary) |
|---|---|
| `gh pr view … --json <fields>` | `mcp__github__pull_request_read` method `get` (state, isDraft, mergeable, reviewDecision, headRefOid, baseRefName, labels, title, mergedAt) |
| `gh pr view … --json statusCheckRollup` | `mcp__github__pull_request_read` method `get_status` (combined) and/or `get_check_runs` |
| `gh api graphql … reviewThreads` (unresolved-threads check) | `mcp__github__pull_request_read` method `get_review_comments` → count threads where `resolved` is false |
| `gh pr ready <pr>` (draft → ready) | `mcp__github__update_pull_request` with `draft: false` |
| `gh pr merge <pr> --squash` | `mcp__github__merge_pull_request` with `merge_method: "squash"` |

### Why the merge is MCP-primary, not `gh pr merge --auto` (issue #3131)

The dispatcher token acts as **`martin-janci`**, which is also the **author**
of every `auto-impl/*` PR. GitHub **blocks self-approval**, so the Phase-5
reviewer can only post a `COMMENT` review — `reviewDecision` can never reach
`APPROVED` for a bot PR. `gh pr merge --auto` respects branch protection
(`required_approving_review_count: 1` on `dev`) and therefore **queues
forever**, which is the deadlock reported in #3131 (16 approved PRs stuck).

The owner-identity REST merge (`mcp__github__merge_pull_request`, with
`enforce_admins: false` on `dev`) lands directly and is the sanctioned bot
merge path. Because that path cannot un-draft a PR, the **draft-promote step
in Step 1 (via `mcp__github__update_pull_request` `draft:false`) must run
first** — a draft PR is not mergeable through the API-only route. Approval for
a bot PR therefore comes from the **dispatcher verdict** fallback below, never
from GitHub `reviewDecision`.

## When to invoke

- A PR has `reviewDecision == APPROVED`, all checks green, no unresolved threads.
- The dispatcher's Phase 5 reviewer agent just returned `verdict=approve`.
- You manually want to "land PR #N".

**Do NOT invoke for:**
- PRs with CI failures (run `ppt-pr-followup` first)
- PRs with unresolved review threads (run `ppt-pr-followup` first)
- PRs blocked by branch protection rules a human must override

**Drafts:** this skill **auto-promotes** a draft PR to ready (`gh pr ready <pr>`)
**iff** the PR has reviewer approval (either `reviewDecision == APPROVED` on
GitHub, or `reviewer_summary.verdict == "approve"` in
`.research/management/assignments.json`) AND all required CI checks are green.
Otherwise the skill refuses to touch a draft and points the caller at
`ppt-pr-followup` (dispatcher mode) for the next step.

## Inputs

| Input          | Default                            | Notes                                              |
| ---            | ---                                | ---                                                |
| `pr_number`    | (required)                         | The PR to merge                                    |
| `repo`         | `martin-janci/property-management` | Full GH slug                                       |
| `base`         | `dev`                              | Used for conflict-resolution merge                 |
| `strategy`     | `squash`                           | `squash` / `rebase` / `merge`                      |
| `delete_branch`| `true`                             | Pass `--delete-branch` to `gh pr merge`            |
| `dry_run`      | `false`                            | Run preconditions + conflict resolve, skip the merge call |
| `mode`         | `merge`                            | `merge` (default — full flow) or `rebase-only` (run Step 2 conflict-resolver + push, then return without merging — used by dispatcher Phase 5.6 to unstick stale-approved PRs) |

## Stacked PRs — refused unless opt-in

If the PR's `baseRefName` is anything other than `dev` or `main`, this is a
stacked PR (PR-on-PR). The mechanical-conflict resolver in Step 2 only knows
how to rebase onto `dev`/`main`, and the dispatcher's `assignments.json` only
tracks PRs targeting `dev`. By default this skill refuses to merge such PRs.

```bash
BASE_REF=$(gh pr view "$PR" --repo "$REPO" --json baseRefName -q .baseRefName)
case "$BASE_REF" in
  dev|main) ;;
  *)
    if [ "${ALLOW_STACKED:-0}" != "1" ]; then
      echo "merged=false pr=$PR note=this PR is stacked (base=$BASE_REF); refusing to merge until base is dev/main"
      exit 0
    fi
    ;;
esac
```

Resolution: the PR author should merge the bottom of the stack first, then
retarget this PR's base to `dev` via `gh pr edit "$PR" --base dev`, then
re-invoke `ppt-pr-merge`.

## Step 1 — Preconditions (HARD GATES — abort if any fail)

```bash
PR=<pr_number>
REPO=<repo>

# Read full PR state
gh pr view "$PR" --repo "$REPO" --json \
  number,state,isDraft,mergeable,reviewDecision,statusCheckRollup,headRefName,headRefOid,baseRefName,labels
```

**Human-gate label check (P6).** If the PR carries the `needs-human-review`
label, refuse regardless of approval / CI status. This overrides any
auto-promote-from-draft behavior — an approve + green CI is not enough when
a human gate is set.

```bash
HAS_GATE=$(gh pr view "$PR" --repo "$REPO" --json labels \
  --jq '[.labels[].name] | index("needs-human-review") // empty')
if [ -n "$HAS_GATE" ]; then
  echo "merged=false pr=$PR note=blocked-by-needs-human-review-label"
  exit 0
fi
```

**Clearing the gate (human or automation):** Once a human reviewer has approved, remove the label manually:
```bash
gh pr edit "$PR" --repo martin-janci/property-management --remove-label needs-human-review
```
After the label is removed, `ppt-pr-merge` will proceed normally on the next invocation.

Abort with `merged=false note=<reason>` if ANY of:

| Check | Abort if |
|---|---|
| `state` | != `"OPEN"` (already merged or closed) |
| `reviewDecision` | != `"APPROVED"` (see "approval source" below; allow `null` ONLY when repo has no required reviews) |
| `statusCheckRollup[].conclusion` | any of `"FAILURE"`, `"CANCELLED"`, `"TIMED_OUT"`, `"ACTION_REQUIRED"` |
| `statusCheckRollup[].status` | any `"IN_PROGRESS"`/`"QUEUED"` → return `merged=false note=ci-pending` (caller can retry later) |

### Approval source (GH `reviewDecision` OR dispatcher verdict)

`reviewDecision` is the primary signal. If it is missing/`null` (the dispatcher's
reviewer agents review via `gh pr review --approve` so this is usually populated,
but some repos / draft PRs return `null`), fall back to the dispatcher's
`reviewer_summary` in `.research/management/assignments.json`:

```bash
# Read dispatcher verdict for the row whose pr_number == <PR>
VERDICT=$(jq -r --argjson n "$PR" '
  .assignments[]
  | select(.pr_number == $n)
  | .reviewer_summary
  | tostring
  | capture("^verdict=(?<v>approve|changes|block|reject)").v // empty
' .research/management/assignments.json 2>/dev/null)
```

Treat `VERDICT == "approve"` as approval-equivalent. Any other value (or
missing assignments.json row) is **not** approval.

### Draft handling — auto-promote on approve, otherwise refuse

If `isDraft == true`:

1. Compute the approval state using both sources above:
   `APPROVED = (reviewDecision == "APPROVED") OR (VERDICT == "approve")`.
2. If `APPROVED` AND CI is green per the table above: promote the PR.
   MCP-primary — un-draft via `mcp__github__update_pull_request`
   (`owner=martin-janci repo=property-management pullNumber=$PR draft:false`),
   then re-read PR state once (`mcp__github__pull_request_read` method `get`);
   `isDraft` should now be false. Fallback (local shell only):
   ```bash
   gh pr ready "$PR" --repo "$REPO"   # 403'd in cloud — use the MCP tool above
   ```
   This draft-promote step is **mandatory before merge** for bot PRs: the
   API-only merge route cannot un-draft, so skipping it leaves the PR
   structurally unmergeable (root cause of #3131). Then continue with the rest
   of Step 1 (unresolved-threads check) and the normal merge flow.
3. If NOT approved (no verdict, or verdict ∈ `{changes, block, reject}`):
   abort with
   `merged=false note=draft-unapproved (call ppt-pr-followup to drive the review loop)`.
4. If CI is not green: abort via the standard CI path
   (`merged=false note=ci-pending|ci-failed`). **Never promote a draft whose
   CI isn't green.**

Also check unresolved review threads (the REST `reviewDecision` doesn't catch
comments-only threads). MCP-primary: `mcp__github__pull_request_read` method
`get_review_comments` (`owner=martin-janci repo=property-management
pullNumber=$PR`) returns review threads; count the ones whose `resolved` flag
is false. Fallback (local shell only — GraphQL is 403'd in cloud):

```bash
gh api graphql -f query='
  query($owner:String!, $repo:String!, $pr:Int!){
    repository(owner:$owner, name:$repo){
      pullRequest(number:$pr){
        reviewThreads(first:50){nodes{id isResolved}}
      }
    }
  }' -f owner=martin-janci -f repo=property-management -F pr=$PR \
  | jq '[.data.repository.pullRequest.reviewThreads.nodes[] | select(.isResolved==false)] | length'
```

Abort with `merged=false note=unresolved-threads=<count>` if count > 0.

## Step 2 — Mergeable check + conflict resolution

If `mergeable == "MERGEABLE"`: jump to Step 3.

If `mergeable == "CONFLICTING"`: try the auto-resolver. Clone the PR branch to a temp worktree, merge base, and handle known mechanical conflicts.

```bash
HEAD_REF=$(gh pr view "$PR" --repo "$REPO" --json headRefName -q .headRefName)
TMP=$(mktemp -d)/ppt-pr-merge
git worktree add "$TMP" "$HEAD_REF"
cd "$TMP"
git fetch origin "$base"
git merge --no-ff "origin/$base" -m "Merge branch '$base' into $HEAD_REF (auto: ppt-pr-merge)"
```

If merge fails, inspect `git diff --name-only --diff-filter=U`. **Auto-resolve only these patterns:**

| Conflict in path | Resolution strategy |
|---|---|
| `backend/.sqlx/*.json` | Take base, then regenerate: `cd backend && cargo sqlx prepare --workspace` |
| `backend/Cargo.lock` | Take base, then regenerate: `cd backend && cargo update -p <root-crate> --precise <head-version>` (or simpler: `cargo build` and let it relock) |
| `docs/api/openapi.yaml` | Take base, then regenerate: `cd docs/api/typespec && npx tsp compile .` |
| `frontend/packages/api-client/src/**/*.ts` (generated) | Take base, then regenerate: `pnpm -F @ppt/api-client generate && pnpm -F @ppt/api-client build` |
| `frontend/pnpm-lock.yaml` | Take base, then regenerate: `pnpm install --no-frozen-lockfile` |
| `VERSION` | Always take base (CI manages this) |
| Any `*.lock` / `*.lockfile` we know how to regenerate | Take base, regenerate |
| `mobile-native/gradle.properties` (version line only) | Take base |
| i18n locale JSON — `frontend/apps/*/src/locales/*.json`, `frontend/apps/*/messages/*.json`, `**/i18n/**/*.json` | **Key-union three-way merge** — run `scripts/merge-locale-json.py --git <path>` (see below). Resolves the recurring "two PRs add different keys to the same bundle" conflict (#3357); refuses (exit 2) only on a genuine same-key-divergent change. |
| `.research/**` (dispatcher-owned state carried on a stale branch) | **Always take base.** `.research/**` is owned by the dispatcher on `dev`; a branch that carried an older copy would regress dispatcher state on squash-merge (#3528). `git checkout --ours -- <path> && git add <path>` (or `git rm` if base deleted it). The orphaned-base driver below does this automatically. |

### i18n locale-JSON key-union resolver (`merge-locale-json.py`)

The common non-mechanical conflict that dead-ends Phase 5.6 is two PRs adding
*different* keys to the same locale bundle — the union of both sides, which git
flags as a whole-object conflict. For each conflicted locale path, run the
structural three-way merger instead of aborting:

```bash
# Inside the conflicted merge, for each UU locale path:
python3 .claude/skills/ppt-pr-merge/scripts/merge-locale-json.py --git "$p"
rc=$?
case "$rc" in
  0) git add "$p" ;;                 # key-union resolved — stage it
  2) echo "genuine locale conflict in $p"; git merge --abort; … ;;  # abort, same as any real conflict
  *) echo "resolver error in $p";     git merge --abort; … ;;
esac
```

It merges by key-union with deterministic ordering (base order preserved, then
ours-only, then theirs-only keys; `--sort-keys` for strict alphabetical),
preserves non-ASCII (sk/cs/de) verbatim, and **never silently picks a winner**:
a key both sides changed to different values, or an object-vs-scalar mismatch,
exits `2` and is handled exactly like any other real code conflict (abort). Run
`scripts/test-merge-locale-json.sh` after touching the resolver.

### Orphaned-base rebase driver (`rebase-pr-onto-base.sh`)

The other non-mechanical dead-end (#3357 remainder) is not a *content* conflict
at all — it is a **wrong-base** conflict. `dev` history is periodically rewritten
after an `auto-impl/*` branch is cut (#3301/#3333/#3676/#3677), so the branch's
fork point stops being an ancestor of `origin/dev`. A plain `git rebase origin/dev`
then has no merge base and replays the whole tree as 100+ add/add conflicts that
look like real code conflicts but are not. The fix is `git rebase --onto`,
replaying only the PR's own commits. Instead of hand-driving that, use the driver
(it also auto-takes base for stale `.research/**`, the row above):

```bash
# Fork point = parent of the PR's first commit (survives dev rewrites):
FP=$(gh pr view "$PR" --repo "$REPO" --json commits \
       -q '.commits[0].oid' | xargs -I{} git rev-parse {}^ 2>/dev/null)
.claude/skills/ppt-pr-merge/scripts/rebase-pr-onto-base.sh \
  --branch "$HEAD_REF" --base origin/dev ${FP:+--fork-point "$FP"}
```

Exit `0` = rebased clean (plain or `--onto`), ready to verify + push. Exit `2` =
genuine non-`.research` conflict left stopped for the Step 2 table above (prints
`conflict-in:<paths>`). Exit `3` = orphaned history with no determinable fork
point — pass an explicit `--fork-point`. It never resolves a source conflict and
never pushes. Run `scripts/test-rebase-pr-onto-base.sh` after touching it.

**Anything else (real code conflicts)** → abort:

```bash
git merge --abort
git worktree remove --force "$TMP"
```

Return `merged=false note=conflict-in:<comma-separated-paths>`. Do NOT push partial resolutions.

If auto-resolve succeeded:
1. Verify the resolution: per-stack quick check (`cargo check -p <crate>`, `pnpm -F <pkg> typecheck`, etc. — pick smallest applicable from `ppt-tests`).
2. Stage + commit: `git add -A && git commit --no-edit` (uses the merge message).
3. Push: `git push origin "$HEAD_REF"`.
4. `git worktree remove --force "$TMP"`.
5. Re-check `mergeable` (GH needs ~10s to recompute):
   ```bash
   for i in 1 2 3 4 5; do
     sleep 5
     M=$(gh pr view "$PR" --repo "$REPO" --json mergeable -q .mergeable)
     [ "$M" = "MERGEABLE" ] && break
   done
   ```
   If still not `MERGEABLE` after 25s → return `merged=false note=mergeable-recompute-timeout`.

### `mode=rebase-only` short-circuit

If invoked with `mode=rebase-only`, complete Step 2 (auto-resolve and push)
then **return without invoking `gh pr merge`**. Return contract is the same
shape, but the value semantics shift:

```
merged=<true|false> pr=<n> note=rebase-only:<rebased|conflict-in:<paths>|already-clean>
```

- `merged=true note=rebase-only:rebased` — base merged, mechanical conflicts auto-resolved, push succeeded.
- `merged=true note=rebase-only:already-clean` — branch was already MERGEABLE; no push needed.
- `merged=false note=rebase-only:conflict-in:<paths>` — real code conflict; manual rebase required.

The dispatcher's Phase 5.6 uses this mode. Phase 5.5 (next cycle) will pick
the now-clean PR up and run the full merge flow.

## Step 3 — Merge

MCP-primary — land the squash merge via the owner-identity REST merge:

```
mcp__github__merge_pull_request(
  owner="martin-janci", repo="property-management",
  pullNumber=$PR, merge_method="squash",
  commit_title=<PR title>,            # read via mcp__github__pull_request_read get
  expectedHeadSha=<headRefOid>)       # optional guard against a racing push
```

This lands directly because the owner identity merges with
`enforce_admins: false` on `dev`. **Do NOT use `gh pr merge --auto` for bot
PRs** — it respects the `required_approving_review_count: 1` protection, and a
self-authored bot PR can never reach `APPROVED`, so `--auto` queues forever
(the #3131 deadlock). The draft-promote step in Step 1 must already have run,
or this call fails on a draft PR.

Fallback (local shell only — 403'd in cloud):

```bash
gh pr merge "$PR" --repo "$REPO" --squash --delete-branch \
  --subject "$(gh pr view "$PR" --repo "$REPO" --json title -q .title)"
```

(Branch deletion after merge is best-effort; skip it if no MCP ref-delete tool
is wired — an orphan `auto-impl/*` branch is non-fatal.)

## Step 4 — Confirm + return

Wait briefly, then confirm the merged state via
`mcp__github__pull_request_read` method `get` (fields `state`, `mergedAt`).
Fallback (local shell only):

```bash
sleep 5
STATE=$(gh pr view "$PR" --repo "$REPO" --json state -q .state)
MERGED_AT=$(gh pr view "$PR" --repo "$REPO" --json mergedAt -q .mergedAt)
```

If `STATE == "MERGED"`: return `merged=true pr=<n> at=<mergedAt> note=squash-merged`.
If `STATE == "OPEN"` but a `--auto` fallback was accepted: return `merged=queued pr=<n> note=auto-merge-queued (will land when conditions met)`.
Else: return `merged=false pr=<n> note=unexpected-state:<STATE>`.

## Return contract (ONE LINE — dispatcher parses this)

```
merged=<true|false|queued> pr=<n> note=<short text>
```

The dispatcher does NOT manually update assignments.json on merge — Phase 2
of the next cron cycle will catch the GH MERGED state and flip the row to
`merged` (terminal). Legacy rows with `done` are treated as equivalent. This
skill never touches assignments.json directly.

## Hard rules

- GitHub network I/O is MCP-primary (`mcp__github__*`); `gh pr merge` /
  `gh pr ready` / `gh api graphql` are 403'd in cloud and are fallbacks only.
- Merge bot PRs with `mcp__github__merge_pull_request` (squash), never
  `gh pr merge --auto` — a self-authored PR can't reach `APPROVED`, so `--auto`
  deadlocks (#3131). Bot approval comes from the dispatcher verdict, not GH.
- Drafts are auto-promoted on approve (via `mcp__github__update_pull_request`
  `draft:false`); otherwise refuse. Never merge a draft that has not been
  promoted to ready via that path in Step 1 — the API merge route can't un-draft.
- Never merge a PR with failing or in-progress CI.
- Never merge a PR with unresolved review threads.
- Never merge a PR carrying the `needs-human-review` label, even if approved + green (P6).
- Auto-resolve ONLY the mechanical patterns listed in Step 2; real code conflicts always abort.
- Always verify the auto-resolved branch with a quick per-stack check before pushing.
- Never bypass branch protection (no `--admin` flag from this skill — humans only).
- Never modify `assignments.json` here; that's the dispatcher's job.

## Install (local user)

```bash
bash .claude/skills/ppt-pr-merge/install.sh
```

The cloud routine reads this skill directly from the repo checkout.

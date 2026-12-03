# Dispatcher Phase 5.6 — stale-approved-PR rebaser subagent prompt

> Extracted from `dispatcher-prompt.md` Phase 5.6 for token economy (PAP-164).
> The dispatcher spawns this subagent (cap 1 parallel) for an approved PR that
> is `CONFLICTING` and stale, and points it here; the subagent reads this file
> in its own fresh context.
>
> **Runtime inputs** (the dispatcher passes concrete values in its spawn
> message): `<n>` (PR number), `<head_ref>` / `<branch>` (head branch).
> Substitute wherever they appear below. NOTE: the subagent MUST NOT touch
> `rebase_attempts` — the dispatcher owns that counter (single-writer rule).

---

You are a PR rebaser for a stale approved PR. Inputs: `pr_number=<n>`,
`branch=<head_ref>`, `base=dev`. Do this exactly:

0. **Workspace isolation (MANDATORY — issue #7).** Run the standard
   worktree preamble injected into your brief (the "Subagent workspace
   isolation" preamble; canonical source: the "Subagent workspace
   isolation" section of `.research/dispatcher-prompt.md`) — export
   `TASK_ID=pr-<n>`, `BRANCH=<head_ref>`. All subsequent
   git operations run inside `/tmp/ppt-worktrees/pr-<n>/`. NEVER
   `gh pr checkout` in the dispatcher's working tree — it displaces
   `dev` and breaks Phase 6 of this run.
1. `gh pr checkout <n> --repo martin-janci/property-management`
2. **Unshallow before rebasing (issue #3781).** The dispatcher's clone (and
   therefore the worktree the preamble cuts from it) can be a *shallow* clone
   — e.g. a CI/cloud checkout made with `git clone --depth=…`. A shallow clone
   shares no common ancestor with `origin/dev`, so `git rebase origin/dev`
   fails *immediately* ("fatal: no merge base" / "could not find merge base")
   with nothing resolved, silently burning a `rebase_attempts` slot each run
   until the row hits the `rebase_attempts < 3` safety stop and dead-ends. Fetch
   full history first, guarded so it is a genuine no-op on an already-complete
   clone (`--is-shallow-repository` prints `false` there and the block is skipped):
   ```bash
   if [ "$(git rev-parse --is-shallow-repository)" = "true" ]; then
     # Deepen to the full history so a merge-base with origin/dev exists.
     git fetch --unshallow origin || git fetch --depth=2147483647 origin
   fi
   git fetch origin dev
   ```
3. **Rebase — orphaned-base aware (issue #3357 non-mechanical remainder).**
   Do NOT run a bare `git rebase origin/dev` and classify the fallout by hand.
   `dev`'s history is periodically rewritten after a branch is cut (#3301,
   #3333, #3676, #3677); the branch's fork point then stops being an ancestor of
   `origin/dev`, so a plain rebase has *no merge base* and replays the whole
   tree as 100+ add/add conflicts that look like a "real code conflict" but are
   not. Use the driver, which detects that case and replays only the PR's own
   commits with `git rebase --onto`, and also takes `dev`'s version of any
   stale `.research/**` the branch carried (#3528, dispatcher-owned on `dev`):
   ```bash
   # Fork point = parent of the PR's first commit (robust across dev rewrites):
   FP=$(gh pr view <n> --repo martin-janci/property-management \
          --json commits -q '.commits[0].oid' | xargs -I{} git rev-parse {}^ 2>/dev/null)
   .claude/skills/ppt-pr-merge/scripts/rebase-pr-onto-base.sh \
     --branch <head_ref> --base origin/dev ${FP:+--fork-point "$FP"}
   rc=$?
   ```
   - `rc=0` → rebase is clean (plain or `--onto`); proceed to push (step 4).
   - `rc=2` → genuine non-`.research` conflict; the driver leaves the rebase
     stopped and prints `conflict-in:<paths>`. If every path is a **mechanical**
     path (sqlx, Cargo.lock, generated openapi/api-client, pnpm-lock.yaml,
     VERSION) or an **i18n locale JSON**, resolve it per the `ppt-pr-merge`
     Step 2 table (locale paths via `scripts/merge-locale-json.py --git <p>`),
     `git rebase --continue`, then push. Otherwise `git rebase --abort` and
     `gh pr comment <n> --body "Auto-rebase aborted: real code conflict in
     <paths>. Manual rebase required."`, return
     `rebased=false note=conflict-in:<paths>`.
   - `rc=3` → orphaned history and the fork point could not be determined; pass
     an explicit `--fork-point` (the `FP` above). If `FP` is also empty, return
     `rebased=false note=no-fork-point` for operator attention.
   Run `scripts/test-rebase-pr-onto-base.sh` after touching the driver.
4. `git push --force-with-lease origin <branch>`
5. Return EXACTLY: `rebased=<true|false> pr=<n> note=<short>`

#!/usr/bin/env bash
# rebase-pr-onto-base.sh — orphaned-base-aware rebase driver for stale approved PRs.
#
# Why this exists (dispatcher stall #3357, non-mechanical remainder):
#   #3718 landed the mechanical locale-JSON key-union resolver. The *remaining*
#   recurring non-mechanical dead-end is NOT a content conflict at all — it is a
#   WRONG-BASE conflict:
#
#     * Orphaned base (#3301/#3333/#3676/#3677). `dev` history is periodically
#       rewritten after an `auto-impl/*` branch is cut. The commit the branch
#       forked from is then no longer an ancestor of `origin/dev`, so a plain
#       `git rebase origin/dev` has NO merge base and replays the branch's whole
#       tree as 100+ add/add conflicts. The Phase 5.6 rebaser classifies that as
#       a "real code conflict" and aborts — burning a `rebase_attempts` slot each
#       run until the row dead-ends at the cap, though the real diff is tiny.
#       The correct recovery (verified by hand across those PRs) is
#       `git rebase --onto origin/dev <fork-point>`, which replays ONLY the PR's
#       own commits onto current `dev`.
#
#     * Stale `.research/**` on long-lived branches (#3528). `.research/**` is
#       owned by the dispatcher on `dev`; a branch that carried an older copy
#       would regress dispatcher state on squash-merge. The safe, always-correct
#       resolution is to take the base (`dev`) version of every `.research/**`
#       path. Doing so here clears what would otherwise be reported as a real
#       conflict and dead-end the rebase.
#
# What it does:
#   1. Deepens a shallow clone (idempotent) so a merge base can exist (#3781).
#   2. Detects whether <branch> shares history with <base>:
#        - shared history  -> plain `git rebase <base>`
#        - orphaned        -> `git rebase --onto <base> <fork-point>` (needs a
#                             fork point; see --fork-point / auto-detection).
#   3. While the rebase is stopped on conflicts, auto-resolves `.research/**`
#      paths by taking the base version and `--continue`s. ANY other conflicting
#      path is left untouched: the script prints the remaining paths and exits 2
#      so the caller resolves them with the existing Step 2 table (mechanical +
#      locale-JSON key-union resolver) or aborts.
#
# It NEVER resolves a genuine source conflict and never force-pushes — pushing is
# the caller's job (rebaser-prompt.md Step 4), so a bad run is always recoverable
# with `git rebase --abort`.
#
# Usage:
#   rebase-pr-onto-base.sh --branch <ref> [--base origin/dev] [--fork-point <sha>]
#                          [--no-research-take-base] [--dry-run]
#
# Options:
#   --branch <ref>          Branch to rebase (required). Must be checked out or
#                           nameable; the script checks it out if needed.
#   --base <ref>            Target base. Default: origin/dev.
#   --fork-point <sha>      Commit the branch was cut from. Only used (and only
#                           required) when history is orphaned. If omitted in the
#                           orphaned case the script tries to auto-detect it
#                           (reflog / `merge-base --fork-point`); on failure it
#                           exits 3 telling the caller to pass it explicitly.
#                           Canonical source for the caller: the parent of the
#                           PR's first commit —
#                             gh pr view <n> --json commits \
#                               -q '.commits[0].oid' | xargs -I{} git rev-parse {}^
#   --no-research-take-base Do NOT auto-resolve `.research/**` to base; report it
#                           as a normal conflict instead.
#   --dry-run               Classify only (print strategy + fork point), mutate
#                           nothing. Exit 0.
#
# Exit codes:
#   0  rebase completed clean (branch now based on <base>); ready to push.
#   2  stopped on non-.research conflicts; remaining UU paths printed on stdout
#      as `conflict-in:<comma,paths>`. A `git rebase --abort` has NOT been run —
#      the caller decides (resolve via Step 2 table, or abort).
#   3  orphaned history and no fork point could be determined; pass --fork-point.
#   1  usage / environment error.
#
# Output (stdout, machine-readable last line):
#   strategy=<plain|onto|dry-run> rebased=<true|false|pending> \
#     [fork_point=<sha>] [research_resolved=<n>] [note=<short>]

set -uo pipefail

die()  { printf 'rebase-pr-onto-base: %s\n' "$*" >&2; exit 1; }

BRANCH=""
BASE="origin/dev"
FORK_POINT=""
RESEARCH_TAKE_BASE=1
DRY_RUN=0

while [ $# -gt 0 ]; do
  case "$1" in
    --branch)               BRANCH="${2:-}"; shift 2 ;;
    --base)                 BASE="${2:-}"; shift 2 ;;
    --fork-point)           FORK_POINT="${2:-}"; shift 2 ;;
    --no-research-take-base) RESEARCH_TAKE_BASE=0; shift ;;
    --dry-run)              DRY_RUN=1; shift ;;
    -h|--help)              sed -n '2,70p' "$0"; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

[ -n "$BRANCH" ] || die "--branch is required"
git rev-parse --git-dir >/dev/null 2>&1 || die "not inside a git repository"

# ---- 1. Deepen a shallow clone so a real merge base can exist (#3781) --------
if [ "$(git rev-parse --is-shallow-repository 2>/dev/null)" = "true" ]; then
  if git remote get-url origin >/dev/null 2>&1; then
    git fetch --unshallow origin >/dev/null 2>&1 \
      || git fetch --depth=2147483647 origin >/dev/null 2>&1 || true
  fi
fi

# Resolve refs up front so a typo fails fast rather than mid-rebase.
BASE_SHA="$(git rev-parse --verify "$BASE" 2>/dev/null)" \
  || die "base ref not found: $BASE (fetch it first)"
BRANCH_SHA="$(git rev-parse --verify "$BRANCH" 2>/dev/null)" \
  || die "branch ref not found: $BRANCH"

# ---- 2. Shared history, or orphaned? ----------------------------------------
if git merge-base "$BASE_SHA" "$BRANCH_SHA" >/dev/null 2>&1; then
  STRATEGY="plain"
else
  STRATEGY="onto"
  if [ -z "$FORK_POINT" ]; then
    # Best-effort auto-detection. `merge-base --fork-point` reads the reflog of
    # the upstream; it only works if this clone observed the pre-rewrite base.
    FORK_POINT="$(git merge-base --fork-point "$BASE" "$BRANCH" 2>/dev/null || true)"
  fi
  if [ -z "$FORK_POINT" ]; then
    echo "strategy=onto rebased=false note=no-fork-point"
    printf 'rebase-pr-onto-base: orphaned history (%s has no merge base with %s) and no fork point could be auto-detected. Pass --fork-point <sha> (parent of the PR first commit).\n' \
      "$BRANCH" "$BASE" >&2
    exit 3
  fi
  FORK_POINT="$(git rev-parse --verify "$FORK_POINT^{commit}" 2>/dev/null)" \
    || die "fork point not a commit: $FORK_POINT"
fi

if [ "$DRY_RUN" -eq 1 ]; then
  if [ "$STRATEGY" = "onto" ]; then
    echo "strategy=onto rebased=pending fork_point=$FORK_POINT note=dry-run"
  else
    echo "strategy=plain rebased=pending note=dry-run"
  fi
  exit 0
fi

# ---- 3. Run the rebase, auto-resolving `.research/**` to base on the way -----
git checkout -q "$BRANCH" 2>/dev/null || die "cannot check out $BRANCH"

set +e
if [ "$STRATEGY" = "onto" ]; then
  git rebase --onto "$BASE_SHA" "$FORK_POINT" >/dev/null 2>&1
else
  git rebase "$BASE_SHA" >/dev/null 2>&1
fi
rc=$?
# NOTE: errexit (set -e) is deliberately left OFF here — it is NOT part of the
# top-level shell opts (`set -uo pipefail`), and the conflict-continue loop below
# relies on the `rc=$?` capture idiom after `git rebase --continue`, which
# legitimately returns non-zero while more commits remain to replay (and so do
# the `git diff --quiet` / checkout probes). Under errexit that expected
# non-zero would abort the whole script mid-rebase instead of iterating to the
# next commit. Genuine failures are still caught by the explicit `|| die`,
# `rc=$?` and exit-code checks used throughout this script.

RESEARCH_RESOLVED=0

# Rebase conflict loop. Bounded so a pathological branch cannot spin forever:
# at most one iteration per replayed commit plus slack.
MAX_STEPS=200
steps=0
while [ "$rc" -ne 0 ] && [ -d "$(git rev-parse --git-path rebase-merge 2>/dev/null)" ]; do
  steps=$((steps + 1))
  if [ "$steps" -gt "$MAX_STEPS" ]; then
    git rebase --abort >/dev/null 2>&1 || true
    echo "strategy=$STRATEGY rebased=false note=too-many-steps"
    exit 1
  fi

  mapfile -t UU < <(git diff --name-only --diff-filter=U)
  if [ "${#UU[@]}" -eq 0 ]; then
    # Nothing conflicting but rebase stopped (e.g. empty commit). Skip it.
    GIT_EDITOR=true git rebase --continue >/dev/null 2>&1
    rc=$?
    continue
  fi

  remaining=()
  for p in "${UU[@]}"; do
    if [ "$RESEARCH_TAKE_BASE" -eq 1 ] && [[ "$p" == .research/* ]]; then
      # Dispatcher owns `.research/**` on the base; take the base (onto) side.
      # During a rebase the "onto"/base side is stage 2 = --ours.
      if git checkout --ours -- "$p" 2>/dev/null; then
        git add -- "$p"
        RESEARCH_RESOLVED=$((RESEARCH_RESOLVED + 1))
      elif git rm -q -- "$p" 2>/dev/null; then
        # Path deleted on base and modified on branch: honour the base deletion.
        RESEARCH_RESOLVED=$((RESEARCH_RESOLVED + 1))
      else
        remaining+=("$p")
      fi
    else
      remaining+=("$p")
    fi
  done

  if [ "${#remaining[@]}" -gt 0 ]; then
    # Genuine non-.research conflict. Leave the rebase stopped for the caller.
    IFS=,; echo "strategy=$STRATEGY rebased=false research_resolved=$RESEARCH_RESOLVED note=conflict-in:${remaining[*]}"; unset IFS
    printf 'conflict-in:%s\n' "$(IFS=,; echo "${remaining[*]}")"
    exit 2
  fi

  # All conflicts in this step were `.research/**` → resolved to base. Continue.
  GIT_EDITOR=true git rebase --continue >/dev/null 2>&1
  rc=$?
done

if [ "$rc" -eq 0 ]; then
  if [ "$STRATEGY" = "onto" ]; then
    echo "strategy=onto rebased=true fork_point=$FORK_POINT research_resolved=$RESEARCH_RESOLVED note=ok"
  else
    echo "strategy=plain rebased=true research_resolved=$RESEARCH_RESOLVED note=ok"
  fi
  exit 0
fi

# Rebase failed for a reason other than tracked conflicts (should be rare).
git rebase --abort >/dev/null 2>&1 || true
echo "strategy=$STRATEGY rebased=false note=rebase-failed-rc=$rc"
exit 1

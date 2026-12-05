#!/usr/bin/env bash
# Smoke test for rebase-pr-onto-base.sh — the orphaned-base-aware rebase driver.
#
# Covers the dispatcher-stall #3357 non-mechanical remainder:
#   1. Shared history, clean    -> strategy=plain  rebased=true          (0)
#   2. Orphaned base + fork pt   -> strategy=onto    rebased=true          (0)
#      (the #3301/#3333/#3676/#3677 class: `dev` rewritten, branch orphaned;
#       a plain rebase would explode into whole-tree add/add, `--onto` fixes it)
#   3. Orphaned base, NO fork pt -> exit 3 (asks caller for --fork-point)
#   4. Stale `.research/**` only -> auto-resolved to base, rebased=true     (0)
#      (the #3528 class: branch carried old dispatcher state)
#   5. Genuine source conflict   -> exit 2, prints conflict-in:<paths>
#   6. --no-research-take-base    -> `.research` conflict reported, exit 2
#   7. --dry-run on orphaned base -> strategy=onto, mutates nothing          (0)
#
# Exit 0 = all pass, 1 = a case failed.

set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/rebase-pr-onto-base.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

PASS=0
FAIL=0
ok()  { printf 'ok   %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf 'FAIL %s\n' "$1"; FAIL=$((FAIL + 1)); }

git_q() { git -c init.defaultBranch=main -c user.email=t@t -c user.name=t -c commit.gpgsign=false "$@" >/dev/null 2>&1; }

# Build a fresh repo with a linear base history on branch `dev`.
# Leaves CWD inside the repo. Prints nothing.
new_repo() {
  local d="$WORK/$1"; rm -rf "$d"; mkdir -p "$d"; cd "$d"
  git_q init
  mkdir -p app .research
  printf 'v0\n' > app/main.txt
  printf 'state0\n' > .research/state.json
  git_q add -A; git_q commit -m "base0"
}

# Returns (echoes) the current HEAD sha.
head_sha() { git rev-parse HEAD; }

run() { set +e; out="$("$SCRIPT" "$@" 2>"$WORK/err")"; rc=$?; set -e 2>/dev/null||true; }

# ---- Case 1: shared history, clean rebase -----------------------------------
new_repo c1
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'feature-change\n' > app/feature.txt
git_q add -A; git_q commit -m "feat"
git_q checkout dev 2>/dev/null || git_q checkout -b dev "$BASE0"
git_q checkout "$BASE0" -b devtip 2>/dev/null || true
# advance dev independently (no path overlap)
git_q checkout -B dev "$BASE0"
printf 'v1\n' >> app/main.txt
git_q add -A; git_q commit -m "dev advance"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP"
if [ "$rc" -eq 0 ] && echo "$out" | grep -q "strategy=plain rebased=true"; then
  # feature must now sit on top of DEVTIP
  if git merge-base --is-ancestor "$DEVTIP" HEAD; then ok "case1 plain-clean"; else bad "case1 not based on devtip"; fi
else bad "case1 (rc=$rc out=$out)"; sed 's/^/     /' "$WORK/err"; fi

# ---- Case 2: orphaned base, fork point supplied -> --onto succeeds -----------
new_repo c2
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'novel\n' > app/feature.txt
git_q add -A; git_q commit -m "feat (pr commit)"
PR_FIRST="$(git rev-parse HEAD)"          # the one PR commit
FORK="$(git rev-parse HEAD^)"             # == BASE0, the orphaned base
# Rewrite dev onto a brand-new ROOT so there is NO common ancestor with feature.
git_q checkout --orphan newdev
git_q rm -rf . >/dev/null 2>&1 || true
mkdir -p app .research
printf 'rewritten\n' > app/main.txt
printf 'state-new\n' > .research/state.json
git_q add -A; git_q commit -m "rewritten dev root"
DEVTIP="$(head_sha)"
# Sanity: plain merge-base feature..devtip must be EMPTY (truly orphaned).
if git merge-base "$DEVTIP" "$PR_FIRST" >/dev/null 2>&1; then bad "case2 setup: not orphaned"; fi
git_q checkout feature
run --branch feature --base "$DEVTIP" --fork-point "$FORK"
if [ "$rc" -eq 0 ] && echo "$out" | grep -q "strategy=onto rebased=true"; then
  if git merge-base --is-ancestor "$DEVTIP" HEAD && [ -f app/feature.txt ] && grep -q rewritten app/main.txt; then
    ok "case2 orphaned-base --onto"
  else bad "case2 result tree wrong"; fi
else bad "case2 (rc=$rc out=$out)"; sed 's/^/     /' "$WORK/err"; fi

# ---- Case 3: orphaned base, NO fork point -> exit 3 --------------------------
# Reuse c2 layout but drop the fork-point hint. A fresh clone-less repo has no
# upstream reflog, so auto-detect must fail and the script must exit 3.
new_repo c3
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'x\n' > app/feature.txt
git_q add -A; git_q commit -m "feat"
git_q checkout --orphan newdev
git_q rm -rf . >/dev/null 2>&1 || true
mkdir -p app; printf 'r\n' > app/main.txt
git_q add -A; git_q commit -m "rewritten"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP"
if [ "$rc" -eq 3 ] && echo "$out" | grep -q "note=no-fork-point"; then ok "case3 no-fork-point exit3"; else bad "case3 (rc=$rc out=$out)"; fi

# ---- Case 4: stale `.research/**` only -> auto-resolved to base --------------
new_repo c4
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'feat\n' > app/feature.txt            # novel, no overlap
printf 'state-STALE-from-branch\n' > .research/state.json  # will conflict w/ dev
git_q add -A; git_q commit -m "feat + stale research"
git_q checkout -B dev "$BASE0"
printf 'state-DEV-current\n' > .research/state.json        # dev advanced same file
git_q add -A; git_q commit -m "dev updates research state"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP"
if [ "$rc" -eq 0 ] && echo "$out" | grep -q "rebased=true" && echo "$out" | grep -q "research_resolved=1"; then
  if grep -q "state-DEV-current" .research/state.json && [ -f app/feature.txt ]; then
    ok "case4 stale-research-takes-base"
  else bad "case4 wrong research content"; fi
else bad "case4 (rc=$rc out=$out)"; sed 's/^/     /' "$WORK/err"; fi

# ---- Case 5: genuine source conflict -> exit 2 ------------------------------
new_repo c5
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'branch-line\n' >> app/main.txt       # conflicts with dev's edit below
git_q add -A; git_q commit -m "feat edits main"
git_q checkout -B dev "$BASE0"
printf 'dev-line\n' >> app/main.txt
git_q add -A; git_q commit -m "dev edits main"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP"
if [ "$rc" -eq 2 ] && echo "$out" | grep -q "conflict-in:app/main.txt"; then
  ok "case5 genuine-conflict exit2"
  git rebase --abort >/dev/null 2>&1 || true
else bad "case5 (rc=$rc out=$out)"; git rebase --abort >/dev/null 2>&1 || true; fi

# ---- Case 6: --no-research-take-base reports `.research` as a conflict -------
new_repo c6
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'state-STALE\n' > .research/state.json
git_q add -A; git_q commit -m "feat stale research"
git_q checkout -B dev "$BASE0"
printf 'state-DEV\n' > .research/state.json
git_q add -A; git_q commit -m "dev research"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP" --no-research-take-base
if [ "$rc" -eq 2 ] && echo "$out" | grep -q "conflict-in:.research/state.json"; then
  ok "case6 no-research-flag reports conflict"
  git rebase --abort >/dev/null 2>&1 || true
else bad "case6 (rc=$rc out=$out)"; git rebase --abort >/dev/null 2>&1 || true; fi

# ---- Case 7: --dry-run on orphaned base mutates nothing ----------------------
new_repo c7
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'x\n' > app/feature.txt
git_q add -A; git_q commit -m "feat"
FORK="$(git rev-parse HEAD^)"
TIP_BEFORE="$(head_sha)"
git_q checkout --orphan newdev
git_q rm -rf . >/dev/null 2>&1 || true
mkdir -p app; printf 'r\n' > app/main.txt
git_q add -A; git_q commit -m "rewritten"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP" --fork-point "$FORK" --dry-run
if [ "$rc" -eq 0 ] && echo "$out" | grep -q "strategy=onto rebased=pending" && [ "$(git rev-parse HEAD)" = "$TIP_BEFORE" ]; then
  ok "case7 dry-run no-mutation"
else bad "case7 (rc=$rc out=$out head-changed?)"; fi

# ---- Case 8: multi-commit `.research` conflicts -> loop must --continue twice -
# Regression guard for the set -e footgun in the conflict-continue loop: TWO
# feature commits each conflict on `.research/**`, so the first
# `git rebase --continue` stops again at the second commit (returns non-zero).
# Under errexit that non-zero would abort the script mid-rebase; the loop must
# instead iterate and drive the rebase to completion (research_resolved=2).
new_repo c8
BASE0="$(head_sha)"
git_q checkout -b feature
printf 'a\n' > app/a.txt                         # novel -> commit A not empty
printf 'state-STALE-A\n' > .research/state.json  # conflicts with dev
git_q add -A; git_q commit -m "feat A + stale research"
printf 'b\n' > app/b.txt                         # novel -> commit B not empty
printf 'state-STALE-B\n' > .research/state.json  # conflicts again
git_q add -A; git_q commit -m "feat B + stale research"
git_q checkout -B dev "$BASE0"
printf 'state-DEV-current\n' > .research/state.json
git_q add -A; git_q commit -m "dev updates research state"
DEVTIP="$(head_sha)"
git_q checkout feature
run --branch feature --base "$DEVTIP"
if [ "$rc" -eq 0 ] && echo "$out" | grep -q "rebased=true" && echo "$out" | grep -q "research_resolved=2"; then
  if grep -q "state-DEV-current" .research/state.json && [ -f app/a.txt ] && [ -f app/b.txt ] \
     && git merge-base --is-ancestor "$DEVTIP" HEAD; then
    ok "case8 multi-commit-continue loop"
  else bad "case8 wrong result tree"; fi
else bad "case8 (rc=$rc out=$out)"; sed 's/^/     /' "$WORK/err"; git rebase --abort >/dev/null 2>&1 || true; fi

# ---- Summary ---------------------------------------------------------------
cd /
printf '\n%d passed, %d failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]

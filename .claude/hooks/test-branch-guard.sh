#!/usr/bin/env bash
# Unit test for branch-guard.sh.
#
# Feeds synthetic PreToolUse JSON on stdin and asserts whether the guard
# blocks the command. Regression coverage for issue #4284: a force-push to a
# feature branch whose NAME contains "master"/"main" (e.g. pm-scrum-master-*),
# or a shell command that merely mentions those words, must NOT be blocked —
# only a push whose resolved destination ref is exactly main/master is.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GUARD="$SCRIPT_DIR/branch-guard.sh"

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

cd "$TMP"
git init -q
git config user.email "test@example.com"
git config user.name  "test"
git commit --allow-empty -q -m "init"
git branch -q -m main
git branch -q master
git checkout -q -b feature/pm-scrum-master-work

FAIL=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1" >&2; FAIL=1; }

# run_case <name> <on-branch> <expect: block|allow> <command...>
run_case() {
  local name="$1"; local on_branch="$2"; local expect="$3"; local cmd="$4"
  git checkout -q "$on_branch"

  local input out
  input=$(jq -nc --arg c "$cmd" '{tool_name:"Bash", tool_input:{command:$c}}')
  set +e
  out=$(printf '%s' "$input" | bash "$GUARD" 2>/dev/null)
  set -e

  local got="allow"
  if printf '%s' "$out" | grep -q '"decision": "block"'; then
    got="block"
  fi

  if [ "$got" = "$expect" ]; then
    ok "$name ($got as expected)"
  else
    bad "$name (got=$got, expected=$expect; cmd=$cmd)"
  fi
}

echo "==> branch-guard unit tests"

# --- Must BLOCK: force push whose destination ref is main/master ---
run_case "force push to main"                 feature/pm-scrum-master-work block "git push --force origin main"
run_case "short -f push to master"            feature/pm-scrum-master-work block "git push -f origin master"
run_case "force-with-lease HEAD:main"         feature/pm-scrum-master-work block "git push --force-with-lease origin HEAD:main"
run_case "plus-refspec +main is force"        feature/pm-scrum-master-work block "git push origin +main"
run_case "bare force push while on main"      main                         block "git push --force"
run_case "bare -f push while on master"       master                       block "git push -f"

# --- Must BLOCK: force push wrapped inside a quoted sub-command (issue #4349) ---
run_case "wrapped bash -c force push to main" feature/pm-scrum-master-work block 'bash -c "git push --force origin main"'
run_case "wrapped sh -c single-quoted master" feature/pm-scrum-master-work block "sh -c 'git push -f origin master'"
run_case "wrapped bash -c with cd prefix"     feature/pm-scrum-master-work block 'bash -c "cd repo && git push --force origin main"'

# --- Must ALLOW: issue #4284 regressions ---
run_case "scrum-master feature branch (#4284)" feature/pm-scrum-master-work allow "git push --force-with-lease origin auto-impl/pm-scrum-master-quarantine-batch-burn-pg-x"
run_case "branch name contains master substr"  feature/pm-scrum-master-work allow "git push --force origin feature/epic-1-mastermind"
run_case "scrum-master src:dst refspec"         feature/pm-scrum-master-work allow "git push --force-with-lease origin pm-scrum-master-foo:pm-scrum-master-foo"
run_case "issue body merely mentions master"    feature/pm-scrum-master-work allow "gh api repos/x/y/issues -f body='force-push to master and main was blocked'"
run_case "force push feature while on main"     main                         allow "git push --force origin feature/pm-scrum-master-work"
run_case "non-force push to main is allowed"    feature/pm-scrum-master-work allow "git push origin main"
# Quoted git-push text embedded in an issue body must NOT dequote into a real
# invocation (precision guard for the #4349 fix — token 'body='git' does not
# start with a quote, so it stays non-matching).
run_case "quoted git-push text in issue body"   feature/pm-scrum-master-work allow "gh api repos/x/y/issues -f body='git push --force origin main'"
run_case "wrapped bash -c force push feature"   feature/pm-scrum-master-work allow 'bash -c "git push --force origin feature/epic-1-mastermind"'

# --- Unchanged guards still fire ---
run_case "hard reset on main blocks"            main                         block "git reset --hard HEAD~1"
run_case "hard reset on feature allowed"        feature/pm-scrum-master-work allow "git reset --hard HEAD~1"
run_case "rebase on main blocks"                main                         block "git rebase dev"
run_case "rebase on feature allowed"            feature/pm-scrum-master-work allow "git rebase dev"

echo
if [ "$FAIL" = "0" ]; then
  echo "==> branch-guard: PASS"
  exit 0
else
  echo "==> branch-guard: FAIL" >&2
  exit 1
fi

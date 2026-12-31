#!/bin/bash
#
# branch-guard.sh - PreToolUse hook to prevent dangerous git operations
#
# Blocks force pushes to main/master and warns about direct commits.
#
# Hook Event: PreToolUse (matcher: Bash)
#

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TTS_SCRIPT="$SCRIPT_DIR/play-tts.sh"

# Read JSON input from stdin
INPUT=$(cat)

# Parse tool name and command
TOOL_NAME=$(echo "$INPUT" | jq -r '.tool_name // ""')
TOOL_INPUT=$(echo "$INPUT" | jq -r '.tool_input.command // ""')

# Only process Bash tool calls
if [[ "$TOOL_NAME" != "Bash" ]]; then
    exit 0
fi

# Get current branch
BRANCH=$(git branch --show-current 2>/dev/null || echo "")

# Strip at most one layer of surrounding matching quote from a token.
# `read -ra` splits on whitespace regardless of quoting, so a wrapped command
# like `bash -c "git push --force origin main"` yields a leading-quote token
# `"git` and a trailing-quote token `main"`. Dequoting the subcommand tokens
# lets the parser recognise the nested `git push` (issue #4349). Only a quote
# at the very start/end of the token is removed, so a token like `body='git`
# (from an issue body) is left intact and never mistaken for a real `git`.
_dequote_token() {
    local s="$1"
    case "$s" in
        '"'*'"') s="${s#\"}"; s="${s%\"}" ;;
        "'"*"'") s="${s#\'}"; s="${s%\'}" ;;
        '"'*)    s="${s#\"}" ;;
        "'"*)    s="${s#\'}" ;;
        *'"')    s="${s%\"}" ;;
        *"'")    s="${s%\'}" ;;
    esac
    printf '%s' "$s"
}

# Determine whether a command force-pushes to a protected branch (main/master).
#
# The destination is parsed from the actual `git push` invocation and its
# refspec — NOT matched as a bare substring of the whole command. A feature
# branch whose *name* merely contains "master" (e.g. `pm-scrum-master-*`) or a
# shell command that merely mentions "master" in its text (e.g. writing an
# issue body) must never trip the guard. Only a push whose resolved
# destination ref is exactly `main`/`master` is blocked. See issue #4284.
#
# Force-pushes nested in a quoted/wrapped sub-command (e.g.
# `bash -c "git push --force origin main"`) are also caught: the `git`/`push`
# subcommand tokens are dequoted before matching so the leading-quote token
# `"git` produced by `read -ra` still resolves to the subcommand. See #4349.
force_push_to_protected() {
    local cmd="$1"
    local branch="$2"
    local -a tokens
    read -ra tokens <<< "$cmd"
    local n=${#tokens[@]}
    local i j k

    for ((i = 0; i < n; i++)); do
        [[ "$(_dequote_token "${tokens[i]}")" == "git" ]] || continue

        # Skip git's global options to find the subcommand.
        j=$((i + 1))
        while ((j < n)); do
            case "${tokens[j]}" in
                -C|-c) j=$((j + 2)); continue ;;
                --git-dir=*|--work-tree=*|--namespace=*|--*) j=$((j + 1)); continue ;;
                -*) j=$((j + 1)); continue ;;
                *) break ;;
            esac
        done
        [[ "$(_dequote_token "${tokens[j]:-}")" == "push" ]] || continue

        # Parse push arguments: flags, remote, refspecs — stopping at any
        # shell separator that would end this command.
        local forced=0 remote="" t
        local -a refspecs=()
        for ((k = j + 1; k < n; k++)); do
            t="${tokens[k]}"
            case "$t" in
                '&&'|'||'|'|'|';'|'&') break ;;
                --force|--force-with-lease|--force-with-lease=*|--force-if-includes) forced=1 ;;
                --*) : ;;
                -*f*) forced=1 ;;
                -*) : ;;
                *)
                    # Strip surrounding quotes and a trailing shell separator.
                    t="${t%\"}"; t="${t#\"}"; t="${t%\'}"; t="${t#\'}"; t="${t%;}"
                    if [[ -z "$remote" ]]; then
                        remote="$t"
                    else
                        refspecs+=("$t")
                    fi
                    ;;
            esac
        done

        # A leading '+' on any refspec is also a force marker.
        local rs
        for rs in "${refspecs[@]}"; do
            [[ "$rs" == +* ]] && forced=1
        done

        [[ "$forced" -eq 1 ]] || continue

        # No explicit refspec => the push targets the current branch.
        if [[ ${#refspecs[@]} -eq 0 ]]; then
            [[ "$branch" == "main" || "$branch" == "master" ]] && return 0
            continue
        fi

        # Match whole-ref main/master on each destination only.
        local dst
        for rs in "${refspecs[@]}"; do
            rs="${rs#+}"              # drop force marker
            dst="${rs##*:}"          # destination = part after ':' (or whole)
            dst="${dst#refs/heads/}" # tolerate fully-qualified refs
            if [[ "$dst" == "main" || "$dst" == "master" ]]; then
                return 0
            fi
        done
    done

    return 1
}

# Check for dangerous operations

# 1. Block force push to main/master
if [[ "$TOOL_INPUT" =~ git\ push ]]; then
    if force_push_to_protected "$TOOL_INPUT" "$BRANCH"; then
        if [[ -x "$TTS_SCRIPT" ]]; then
            "$TTS_SCRIPT" "Blocked! Force push to main is not allowed."
        fi
        cat << EOF
{
    "decision": "block",
    "reason": "Force push to main/master branch is blocked for safety. Use a feature branch and PR instead."
}
EOF
        exit 0
    fi
fi

# 2. Block hard reset on main/master
if [[ "$TOOL_INPUT" =~ git\ reset\ --hard ]]; then
    if [[ "$BRANCH" == "main" ]] || [[ "$BRANCH" == "master" ]]; then
        if [[ -x "$TTS_SCRIPT" ]]; then
            "$TTS_SCRIPT" "Blocked! Hard reset on main is dangerous."
        fi
        cat << EOF
{
    "decision": "block",
    "reason": "Hard reset on main/master branch is blocked. This operation is destructive and irreversible."
}
EOF
        exit 0
    fi
fi

# 3. Warn about direct commits to main (but allow)
if [[ "$TOOL_INPUT" =~ git\ commit ]] && [[ ! "$TOOL_INPUT" =~ --amend ]]; then
    if [[ "$BRANCH" == "main" ]] || [[ "$BRANCH" == "master" ]]; then
        if [[ -x "$TTS_SCRIPT" ]]; then
            "$TTS_SCRIPT" "Warning: Committing directly to main. Consider using a feature branch."
        fi
        # Allow but warn
        cat << EOF
{
    "warning": "Direct commit to main branch. Consider using feature branches for better collaboration."
}
EOF
    fi
fi

# 4. Block rebase of main
if [[ "$TOOL_INPUT" =~ git\ rebase ]]; then
    if [[ "$BRANCH" == "main" ]] || [[ "$BRANCH" == "master" ]]; then
        if [[ -x "$TTS_SCRIPT" ]]; then
            "$TTS_SCRIPT" "Blocked! Rebasing main is not allowed."
        fi
        cat << EOF
{
    "decision": "block",
    "reason": "Rebasing main/master branch is blocked. This can cause issues for other contributors."
}
EOF
        exit 0
    fi
fi

# Allow operation
exit 0

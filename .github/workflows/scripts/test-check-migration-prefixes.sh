#!/usr/bin/env bash
# Self-test for check-migration-prefixes.sh.
#
# Seeds deliberate fixtures in a scratch directory and asserts the checker's
# exit code for each — this is the "fails before fix / passes after" proof
# for the duplicate-prefix gate (#3996 class of defect):
#
#   1. a directory with two files sharing prefix 00254  -> checker exits 1
#   2. a clean directory with unique prefixes           -> checker exits 0
#   3. a file with no numeric prefix (malformed)        -> checker exits 1
#   4. a missing --dir                                  -> checker exits 64
#   5. the REAL repo migrations directory               -> checker exits 0
#
# Run locally or in CI:
#   bash .github/workflows/scripts/test-check-migration-prefixes.sh

set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
CHECKER="$HERE/check-migration-prefixes.sh"
if ! REPO_ROOT="$(git -C "$HERE" rev-parse --show-toplevel 2>/dev/null)"; then
  REPO_ROOT="$(cd "$HERE/../../.." && pwd)"
fi

fails=0
pass() { echo "  ok   $*"; }
fail() { echo "  FAIL $*"; fails=$((fails + 1)); }

# Run the checker and capture its exit code without tripping `set -e`.
checker_rc() {
  local rc=0
  "$CHECKER" "$@" >/dev/null 2>&1 || rc=$?
  echo "$rc"
}

workdir="$(mktemp -d)"
trap 'rm -f "$CHECKER".notused 2>/dev/null; rm -rf "$workdir"' EXIT

echo "==> test-check-migration-prefixes"

# --- Fixture 1: duplicate prefix -> expect exit 1 ---------------------------
dup_dir="$workdir/dup"
mkdir -p "$dup_dir"
: > "$dup_dir/00253_create_widgets.sql"
: > "$dup_dir/00254_add_gadgets.sql"
: > "$dup_dir/00254_add_gizmos.sql"   # deliberate collision on 00254
rc="$(checker_rc --dir "$dup_dir")"
if [ "$rc" = "1" ]; then
  pass "duplicate prefix 00254 is rejected (exit 1)"
else
  fail "duplicate prefix should exit 1, got $rc"
fi

# --- Fixture 2: clean -> expect exit 0 --------------------------------------
clean_dir="$workdir/clean"
mkdir -p "$clean_dir"
: > "$clean_dir/00001_a.sql"
: > "$clean_dir/00002_b.sql"
: > "$clean_dir/00010_c.sql"
rc="$(checker_rc --dir "$clean_dir")"
if [ "$rc" = "0" ]; then
  pass "unique prefixes are accepted (exit 0)"
else
  fail "clean directory should exit 0, got $rc"
fi

# --- Fixture 3: malformed (no numeric prefix) -> expect exit 1 --------------
bad_dir="$workdir/bad"
mkdir -p "$bad_dir"
: > "$bad_dir/00001_ok.sql"
: > "$bad_dir/add_without_number.sql"
rc="$(checker_rc --dir "$bad_dir")"
if [ "$rc" = "1" ]; then
  pass "non-numeric-prefixed filename is rejected (exit 1)"
else
  fail "malformed filename should exit 1, got $rc"
fi

# --- Fixture 4: missing directory -> expect exit 64 -------------------------
rc="$(checker_rc --dir "$workdir/does-not-exist")"
if [ "$rc" = "64" ]; then
  pass "missing --dir is a usage error (exit 64)"
else
  fail "missing directory should exit 64, got $rc"
fi

# --- Fixture 5: the real repo migrations directory -> expect exit 0 ---------
real_dir="$REPO_ROOT/backend/crates/db/migrations"
if [ -d "$real_dir" ]; then
  rc="$(checker_rc --dir "$real_dir")"
  if [ "$rc" = "0" ]; then
    pass "real migrations directory is clean (exit 0)"
  else
    fail "real migrations directory should be clean (exit 0), got $rc — a duplicate prefix already exists on this branch"
  fi
else
  echo "  skip real migrations dir not found at $real_dir"
fi

echo
if [ "$fails" -eq 0 ]; then
  echo "==> test-check-migration-prefixes: PASS"
  exit 0
else
  echo "==> test-check-migration-prefixes: FAIL ($fails failing assertion(s))"
  exit 1
fi

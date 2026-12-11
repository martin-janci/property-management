#!/usr/bin/env bash
# Duplicate migration-prefix lint.
#
# Why this exists
# ---------------
# SQLx applies migrations in lexical order and keys each one by its full
# filename, but humans and tooling identify a migration by its leading
# numeric prefix (00254_...). When two independent PRs each add a migration
# with the SAME next number — e.g. both branch off `dev` at 00253 and each
# adds a 00254_* file — both PRs pass CI in isolation, yet after both merge
# the migrations directory holds two files sharing prefix 00254. That is the
# #3996 class of defect: a silent collision that is invisible in either PR's
# own diff and only manifests as ambiguous ordering / confusing history on
# `dev`.
#
# This script asserts that no two files under the migrations directory share
# the same leading numeric prefix. It is DB-free and reads only the
# filesystem listing, so it runs anywhere (CI, pre-commit, a laptop) and is
# trivially testable against a fixture directory via --dir.
#
# Usage:
#   check-migration-prefixes.sh [--dir <path>]
#
# Options:
#   --dir <path>   Directory of *.sql migrations to check.
#                  Default: backend/crates/db/migrations (relative to CWD).
#   -h, --help     Show this help.
#
# Exit codes:
#   0  — every migration has a unique numeric prefix.
#   1  — at least one duplicate prefix (or a malformed filename) was found.
#   64 — usage error (bad flag, or --dir points at a missing directory).

set -euo pipefail

MIGRATIONS_DIR="backend/crates/db/migrations"

while [ $# -gt 0 ]; do
  case "$1" in
    --dir)
      if [ $# -lt 2 ]; then
        echo "error: --dir requires a value" >&2
        exit 64
      fi
      MIGRATIONS_DIR="$2"
      shift 2
      ;;
    -h|--help)
      sed -n '2,36p' "$0"
      exit 0
      ;;
    *)
      echo "error: unknown arg: $1" >&2
      exit 64
      ;;
  esac
done

if [ ! -d "$MIGRATIONS_DIR" ]; then
  echo "error: migrations directory not found: $MIGRATIONS_DIR" >&2
  exit 64
fi

# Build a "prefix<TAB>filename" table for every *.sql file. The prefix is the
# run of leading digits before the first non-digit character.
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT

shopt -s nullglob
found_any=0
malformed=""
for f in "$MIGRATIONS_DIR"/*.sql; do
  found_any=1
  base="$(basename "$f")"
  prefix="${base%%[!0-9]*}"
  if [ -z "$prefix" ]; then
    # Filename does not start with a digit — e.g. "add_foo.sql".
    malformed="$malformed $base"
    continue
  fi
  printf '%s\t%s\n' "$prefix" "$base" >> "$tmp"
done

if [ "$found_any" -eq 0 ]; then
  echo "note: no *.sql migrations found under $MIGRATIONS_DIR — nothing to check."
  exit 0
fi

rc=0

# Duplicate numeric prefixes.
dup_prefixes="$(cut -f1 "$tmp" | sort | uniq -d || true)"
if [ -n "$dup_prefixes" ]; then
  rc=1
  echo "::error::Duplicate migration prefixes found under $MIGRATIONS_DIR:"
  while IFS= read -r p; do
    [ -z "$p" ] && continue
    files="$(awk -F'\t' -v pfx="$p" '$1 == pfx { print "    - " $2 }' "$tmp" | sort)"
    echo "  prefix $p is used by:"
    echo "$files"
  done <<< "$dup_prefixes"
fi

# Malformed filenames (no numeric prefix at all).
if [ -n "$malformed" ]; then
  rc=1
  echo "::error::Migration filenames must start with a numeric prefix (NNNNN_name.sql):"
  for m in $malformed; do
    echo "    - $m"
  done
fi

if [ "$rc" -ne 0 ]; then
  echo ""
  echo "Each migration must carry a unique leading numeric prefix. If two"
  echo "branches independently claimed the same number, renumber the later"
  echo "one to max(existing)+1 before merging (see #3996)."
  exit 1
fi

count="$(wc -l < "$tmp" | tr -d ' ')"
echo "OK: $count migration(s) under $MIGRATIONS_DIR all have unique numeric prefixes."

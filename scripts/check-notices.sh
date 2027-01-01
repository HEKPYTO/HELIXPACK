#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tracked="$repo_root/THIRD_PARTY_NOTICES"

if ! command -v cargo >/dev/null 2>&1; then
  echo "check-notices: cargo is required to inspect locked dependencies" >&2
  exit 1
fi
if ! command -v jq >/dev/null 2>&1; then
  echo "check-notices: jq is required to inspect locked dependencies" >&2
  exit 1
fi
if [ ! -s "$tracked" ]; then
  echo "check-notices: missing $tracked; run ./scripts/generate-notices.sh" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
generated="$work/THIRD_PARTY_NOTICES"
"$repo_root/scripts/generate-notices.sh" "$generated" >/dev/null

if ! cmp -s "$tracked" "$generated"; then
  echo "check-notices: THIRD_PARTY_NOTICES is out of date; run ./scripts/generate-notices.sh" >&2
  diff -u "$tracked" "$generated" || true
  exit 1
fi

echo "check-notices: ok"

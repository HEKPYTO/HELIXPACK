#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if ! command -v git >/dev/null 2>&1; then
  echo "check-docs: git is required" >&2
  exit 1
fi

mapfile -t readmes < <(git -C "$repo_root" ls-files '*README.md' | LC_ALL=C sort)
if [ "${#readmes[@]}" -eq 0 ]; then
  echo "check-docs: no tracked README.md files found" >&2
  exit 1
fi

checked=0
errors=0

check_link() {
  local readme="$1"
  local raw="$2"
  local target="$raw"
  if [[ "$target" =~ ^[[:space:]]*\<([^\>]*)\> ]]; then
    target="${BASH_REMATCH[1]}"
  else
    target="${target#"${target%%[![:space:]]*}"}"
    target="${target%%[[:space:]]*}"
  fi
  target="${target%%#*}"
  if [ -z "$target" ]; then
    return 0
  fi
  case "$target" in
    http://*|https://*|mailto:*|tel:*|/*|//*)
      return 0
      ;;
  esac
  if [[ "$target" =~ ^[A-Za-z][A-Za-z0-9+.-]*: ]]; then
    return 0
  fi
  checked=$((checked + 1))
  local dir link_path
  dir="$(dirname "$readme")"
  if [ "$dir" = "." ]; then
    link_path="$repo_root/$target"
  else
    link_path="$repo_root/$dir/$target"
  fi
  if [ ! -e "$link_path" ]; then
    echo "check-docs: broken relative link in $readme: $target" >&2
    errors=$((errors + 1))
  fi
}

for readme in "${readmes[@]}"; do
  while IFS= read -r link; do
    target="${link#*](}"
    target="${target%)}"
    check_link "$readme" "$target"
  done < <(grep -oE '\]\([^)]*\)' "$repo_root/$readme" || true)
  while IFS= read -r definition; do
    target="${definition#*]:}"
    check_link "$readme" "$target"
  done < <(grep -E '^[[:space:]]*\[[^]]+\]:[[:space:]]*' "$repo_root/$readme" || true)
done

if [ "$errors" -ne 0 ]; then
  echo "check-docs: $errors broken relative link(s) among $checked checked link(s)" >&2
  exit 1
fi
echo "check-docs: ok ($checked relative links in ${#readmes[@]} tracked README files)"

#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
output="${1:-$repo_root/THIRD_PARTY_NOTICES}"

if ! command -v cargo >/dev/null 2>&1; then
  echo "generate-notices: cargo is required" >&2
  exit 1
fi
if ! command -v jq >/dev/null 2>&1; then
  echo "generate-notices: jq is required" >&2
  exit 1
fi

work="$(mktemp -d)"
tmp_out="$work/THIRD_PARTY_NOTICES"
cleanup() {
  rm -rf "$work"
}
trap cleanup EXIT

sep=$'\x1f'
targets=(x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu)
packages="$work/packages.tsv"
: > "$packages"

for target in "${targets[@]}"; do
  metadata="$work/$target.json"
  if ! (cd "$repo_root" && cargo metadata --format-version 1 --locked --filter-platform "$target" > "$metadata"); then
    echo "generate-notices: cargo metadata failed for $target" >&2
    exit 1
  fi
  if ! jq -e '.resolve != null and (.packages | length > 0)' "$metadata" >/dev/null; then
    echo "generate-notices: incomplete cargo metadata for $target" >&2
    exit 1
  fi
  jq -r '
    .resolve.nodes[].id as $id
    | .packages[]
    | select(.id == $id and .name != "helixpack")
    | [.name, .version, (.license // ""), (.repository // ""), .manifest_path]
    | join("\u001f")
  ' "$metadata" >> "$packages"
done

LC_ALL=C sort -t "$sep" -k1,1 -k2,2 -k5,5 -u "$packages" -o "$packages"

if [ ! -s "$packages" ]; then
  echo "generate-notices: no dependency packages found" >&2
  exit 1
fi

{
  printf 'HelixPack third-party notices\n'
  printf '===============================\n\n'
  printf 'This file lists third-party Rust crates from the locked dependency graph for the\n'
  printf 'supported Linux x86-64 and Linux arm64 release targets, together with each\n'
  printf 'package license expression, repository URL, and license files from its crate\n'
  printf 'root. HelixPack itself is licensed under Apache License 2.0; see LICENSE.\n'
} > "$tmp_out"

while IFS="$sep" read -r name version license repository manifest; do
  crate_dir="$(dirname "$manifest")"
  if [ ! -d "$crate_dir" ]; then
    echo "generate-notices: missing crate source for $name $version: $crate_dir" >&2
    echo "generate-notices: run cargo fetch --locked to unpack locked registry sources" >&2
    exit 1
  fi
  license_display="${license:-not declared}"
  repository_display="${repository:-not specified}"
  printf '\n================================================================================\n' >> "$tmp_out"
  printf 'Package: %s\nVersion: %s\nLicense: %s\nRepository: %s\n' "$name" "$version" "$license_display" "$repository_display" >> "$tmp_out"

  candidate_list="$work/license-files.txt"
  find "$crate_dir" -maxdepth 1 -type f \( -iname 'license*' -o -iname 'licence*' -o -iname 'copying*' -o -iname 'unlicense*' -o -iname 'copyright*' -o -iname 'notice*' -o -iname 'patents*' \) -print | LC_ALL=C sort > "$candidate_list"
  candidates=()
  mapfile -t candidates < "$candidate_list"

  kept=()
  kept_count=0
  for file in "${candidates[@]}"; do
    duplicate=0
    if [ "$kept_count" -gt 0 ]; then
      for ((index = 0; index < kept_count; index++)); do
        if cmp -s "$file" "${kept[$index]}"; then
          duplicate=1
          break
        fi
      done
    fi
    if [ "$duplicate" -eq 0 ]; then
      kept[$kept_count]="$file"
      kept_count=$((kept_count + 1))
    fi
  done

  if [ "$kept_count" -eq 0 ]; then
    if [ -z "$license" ]; then
      echo "generate-notices: package $name $version has no license file and no license expression" >&2
      exit 1
    fi
    printf 'License files: none\n\n' >> "$tmp_out"
    printf 'No license file was found in the crate root. See the license expression and\nrepository above for the package licensing terms.\n' >> "$tmp_out"
    continue
  fi

  printf 'License files:' >> "$tmp_out"
  for ((index = 0; index < kept_count; index++)); do
    printf ' %s' "$(basename "${kept[$index]}")" >> "$tmp_out"
  done
  printf '\n' >> "$tmp_out"

  for ((index = 0; index < kept_count; index++)); do
    printf '\n%s\n' '--------------------------------------------------------------------------------' >> "$tmp_out"
    printf 'License file: %s\n' "$(basename "${kept[$index]}")" >> "$tmp_out"
    printf '%s\n' '--------------------------------------------------------------------------------' >> "$tmp_out"
    cat "${kept[$index]}" >> "$tmp_out"
    printf '\n' >> "$tmp_out"
  done
done < "$packages"

while [ "$(tail -c 2 "$tmp_out" | wc -l)" -eq 2 ]; do
  truncate -s -1 "$tmp_out"
done

mkdir -p "$(dirname "$output")"
cp "$tmp_out" "$output"
echo "generate-notices: $output"

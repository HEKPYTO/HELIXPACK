#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 2 ]; then
  echo "usage: $0 STAGE_DIR OUTPUT_TAR_GZ" >&2
  exit 2
fi

stage_input="$1"
output_input="$2"

if [ ! -d "$stage_input" ]; then
  echo "package: missing stage directory $stage_input" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256_command=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  sha256_command=(shasum -a 256)
else
  echo "package: sha256sum or shasum is required" >&2
  exit 1
fi

sha256_of() {
  "${sha256_command[@]}" "$1" | cut -d' ' -f1
}

stage="$(cd "$stage_input" && pwd)"
parent="$(dirname "$stage")"
root="$(basename "$stage")"
output_name="$(basename "$output_input")"
mkdir -p "$(dirname "$output_input")"
out_dir="$(cd "$(dirname "$output_input")" && pwd)"
output="$out_dir/$output_name"

export LC_ALL=C
export TZ=UTC
export COPYFILE_DISABLE=1

os_name="$(uname -s)"
tar_version="$(tar --version 2>/dev/null || true)"
case "$tar_version" in
  *"GNU tar"*) tar_kind=gnu ;;
  *) tar_kind=bsd ;;
esac

find "$stage" -type d -exec chmod 0755 {} +
find "$stage" -type f -exec chmod 0644 {} +
chmod 0755 "$stage/helixpack"
find "$stage" -exec touch -t 200001010000.00 {} +

work="$(mktemp -d)"
final_tmp="$out_dir/.$output_name.tmp.$$"
trap 'rm -rf "$work"; rm -f "$final_tmp" "$final_tmp.sha256"' EXIT

list="$work/files.txt"
(
  cd "$parent"
  find "$root" -print | LC_ALL=C sort > "$list"
)

create_archive() {
  local target="$1"
  local tar_path="$work/archive.tar"
  rm -f "$tar_path"
  (
    cd "$parent"
    if [ "$tar_kind" = gnu ]; then
      tar --format=ustar --numeric-owner --owner=0 --group=0 --no-recursion -cf "$tar_path" -T "$list"
    elif [ "$os_name" = Darwin ]; then
      tar --format ustar --numeric-owner --uid 0 --gid 0 --no-mac-metadata --no-recursion -cf "$tar_path" -T "$list"
    else
      tar --format ustar --numeric-owner --uid 0 --gid 0 --no-recursion -cf "$tar_path" -T "$list"
    fi
  )
  gzip -n -9 -c "$tar_path" > "$target"
}

create_archive "$final_tmp"
create_archive "$work/archive-2.tar.gz"
cmp "$final_tmp" "$work/archive-2.tar.gz"

digest="$(sha256_of "$final_tmp")"
printf '%s  %s\n' "$digest" "$output_name" > "$final_tmp.sha256"

mv "$final_tmp" "$output"
mv "$final_tmp.sha256" "$output.sha256"
trap - EXIT
rm -rf "$work"
echo "package: $output"

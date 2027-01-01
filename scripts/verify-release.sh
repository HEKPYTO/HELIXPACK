#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [ "$#" -eq 0 ]; then
  echo "usage: $0 ARCHIVE [ARCHIVE...]" >&2
  exit 2
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256_command=(sha256sum)
  sha256_check=(sha256sum -c)
elif command -v shasum >/dev/null 2>&1; then
  sha256_command=(shasum -a 256)
  sha256_check=(shasum -a 256 -c)
else
  echo "verify-release: sha256sum or shasum is required" >&2
  exit 1
fi

sha256_of() {
  "${sha256_command[@]}" "$1" | cut -d' ' -f1
}

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) host_archive="helixpack-linux-x86_64.tar.gz" ;;
  Linux-aarch64|Linux-arm64) host_archive="helixpack-linux-aarch64.tar.gz" ;;
  Darwin-arm64) host_archive="helixpack-macos-arm64.tar.gz" ;;
  Darwin-x86_64) host_archive="helixpack-macos-x86_64.tar.gz" ;;
  *) host_archive="" ;;
esac

version="$(awk -F'"' '/^version = "/{print $2; exit}' "$repo_root/Cargo.toml")"
if [ -z "$version" ]; then
  echo "verify-release: could not read package version" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

sha256_check_file() {
  local directory="$1"
  local sums="$2"
  if ! (cd "$directory" && "${sha256_check[@]}" "$sums" >/dev/null); then
    echo "verify-release: checksum mismatch for $sums" >&2
    return 1
  fi
}

check_recovery() {
  local bin="$1"
  local dir="$2"
  mkdir -p "$dir"
  printf '>recovery\nACGTACGT\n' > "$dir/input.fa"
  "$bin" compress -o "$dir/good.hlx" "$dir/input.fa"
  cp "$dir/good.hlx" "$dir/corrupt.hlx"
  local size offset byte flipped kind bad existing sentinel
  size="$(wc -c < "$dir/good.hlx" | tr -d ' ')"
  offset=$((size / 2))
  byte="$(od -A n -t u1 -j "$offset" -N 1 "$dir/good.hlx" | tr -d ' ')"
  flipped=$((byte ^ 1))
  printf "\\$(printf '%03o' "$flipped")" | dd of="$dir/corrupt.hlx" bs=1 seek="$offset" conv=notrunc 2>/dev/null
  head -c $((size - 1)) "$dir/good.hlx" > "$dir/truncated.hlx"
  for kind in corrupt truncated; do
    bad="$dir/$kind.hlx"
    if "$bin" test "$bad" >/dev/null 2>&1; then
      echo "verify-release: $kind archive passed test" >&2
      return 1
    fi
    if "$bin" decompress -o "$dir/$kind.out" "$bad" >/dev/null 2>&1; then
      echo "verify-release: $kind archive decompressed" >&2
      return 1
    fi
    if [ -e "$dir/$kind.out" ]; then
      echo "verify-release: $kind archive left partial output" >&2
      return 1
    fi
    existing="$dir/$kind.existing"
    sentinel="$dir/$kind.expected"
    printf 'preserve existing destination\n' > "$existing"
    cp "$existing" "$sentinel"
    if "$bin" decompress -o "$existing" "$bad" >/dev/null 2>&1; then
      echo "verify-release: $kind archive decompressed over existing file" >&2
      return 1
    fi
    if ! cmp "$sentinel" "$existing"; then
      echo "verify-release: $kind archive changed existing destination" >&2
      return 1
    fi
    if [ -n "$(find "$dir" -type f -name '.*.tmp.*' -print)" ]; then
      echo "verify-release: $kind archive left temporary output" >&2
      return 1
    fi
  done
}

verify_archive() {
  local archive_input="$1"
  local archive_dir archive_name archive sidecar combined
  if [ ! -f "$archive_input" ]; then
    echo "verify-release: missing archive $archive_input" >&2
    return 1
  fi
  archive_dir="$(cd "$(dirname "$archive_input")" && pwd)"
  archive_name="$(basename "$archive_input")"
  archive="$archive_dir/$archive_name"
  sidecar="$archive.sha256"
  combined="$archive_dir/SHA256SUMS"

  if [ -f "$sidecar" ]; then
    sha256_check_file "$archive_dir" "$archive_name.sha256"
  fi
  if [ -f "$combined" ]; then
    sha256_check_file "$archive_dir" "SHA256SUMS"
  fi
  if [ ! -f "$sidecar" ] && [ ! -f "$combined" ]; then
    echo "verify-release: missing checksum for $archive_name" >&2
    return 1
  fi

  local extract_dir entries root expected_root expected_file required_file
  extract_dir="$work/extract-$archive_name"
  rm -rf "$extract_dir"
  mkdir -p "$extract_dir"
  if ! tar -xzf "$archive" -C "$extract_dir"; then
    echo "verify-release: could not extract $archive_name" >&2
    return 1
  fi
  entries="$(ls -A "$extract_dir")"
  if [ -z "$entries" ] || [ "$(printf '%s\n' "$entries" | wc -l | tr -d ' ')" -ne 1 ]; then
    echo "verify-release: expected one top-level directory in $archive_name" >&2
    return 1
  fi
  root="$extract_dir/$entries"
  if [ ! -d "$root" ]; then
    echo "verify-release: top-level entry is not a directory in $archive_name" >&2
    return 1
  fi
  case "$archive_name" in
    helixpack-linux-x86_64.tar.gz) expected_root="helixpack-x86_64-unknown-linux-gnu" ;;
    helixpack-linux-aarch64.tar.gz) expected_root="helixpack-aarch64-unknown-linux-gnu" ;;
    helixpack-macos-arm64.tar.gz) expected_root="helixpack-aarch64-apple-darwin" ;;
    helixpack-macos-x86_64.tar.gz) expected_root="helixpack-x86_64-apple-darwin" ;;
    *) expected_root="" ;;
  esac
  if [ -n "$expected_root" ] && [ "$entries" != "$expected_root" ]; then
    echo "verify-release: unexpected top-level directory $entries in $archive_name" >&2
    return 1
  fi
  case "$entries" in
    helixpack-*) ;;
    *)
      echo "verify-release: unexpected top-level directory $entries in $archive_name" >&2
      return 1
      ;;
  esac
  for required_file in helixpack libhelixpack.a README.md LICENSE helixpack.h C-ABI.md helixpack.1 helixpack.bash _helixpack helixpack.fish helixpack.spdx.json; do
    if [ ! -f "$root/$required_file" ] || [ ! -s "$root/$required_file" ]; then
      echo "verify-release: missing $required_file in $archive_name" >&2
      return 1
    fi
  done
  if [ ! -x "$root/helixpack" ]; then
    echo "verify-release: helixpack is not executable in $archive_name" >&2
    return 1
  fi
  local actual_files expected_files
  actual_files="$(cd "$root" && ls -A | LC_ALL=C sort)"
  expected_files="$(printf '%s\n' C-ABI.md LICENSE README.md _helixpack helixpack helixpack.1 helixpack.bash helixpack.fish helixpack.h helixpack.spdx.json libhelixpack.a | LC_ALL=C sort)"
  if [ "$actual_files" != "$expected_files" ]; then
    echo "verify-release: unexpected layout in $archive_name" >&2
    return 1
  fi

  if [ "$archive_name" != "$host_archive" ]; then
    echo "verify-release: layout and checksum ok for $archive_name; execution skipped on $(uname -s)-$(uname -m)"
    return 0
  fi

  local bin reported
  bin="$root/helixpack"
  reported="$("$bin" --version)"
  if [ "$reported" != "helixpack $version" ]; then
    echo "verify-release: version mismatch for $archive_name: $reported" >&2
    return 1
  fi
  HELIXPACK_BIN="$bin" HELIXPACK_TEST_DATA_DIR="$work/no-test-data" "$repo_root/scripts/roundtrip-corpus.sh" >/dev/null
  check_recovery "$bin" "$work/recovery-$archive_name"
  echo "verify-release: ok $archive_name"
}

for archive in "$@"; do
  verify_archive "$archive"
done
echo "verify-release: all archives ok"

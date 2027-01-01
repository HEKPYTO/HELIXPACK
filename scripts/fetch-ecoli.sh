#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
dest="$data_dir/NC_000913.3.fa"
expected="6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7"
url="https://eutils.ncbi.nlm.nih.gov/entrez/eutils/efetch.fcgi?db=nuccore&id=NC_000913.3&rettype=fasta&retmode=text"

if command -v sha256sum >/dev/null 2>&1; then
  sha256_command=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  sha256_command=(shasum -a 256)
else
  echo "ecoli: sha256sum or shasum is required" >&2
  exit 1
fi

sha256_of() {
  "${sha256_command[@]}" "$1" | cut -d' ' -f1
}

mkdir -p "$data_dir"
if [ -f "$dest" ] && [ "$(sha256_of "$dest")" = "$expected" ]; then
  echo "ecoli: $dest"
  exit 0
fi

tmp="$dest.download.$$"
trap 'rm -f "$tmp"' EXIT
curl -4 -fsSL --retry 5 --retry-delay 5 --retry-all-errors --connect-timeout 15 --max-time 180 "$url" -o "$tmp"
actual="$(sha256_of "$tmp")"
if [ "$actual" != "$expected" ]; then
  echo "ecoli: checksum mismatch: $actual" >&2
  exit 1
fi
mv "$tmp" "$dest"
trap - EXIT
echo "ecoli: $dest"

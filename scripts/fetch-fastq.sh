#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
dest="$data_dir/DRR185769_1.fastq"
expected="b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68"
url="https://ftp.sra.ebi.ac.uk/vol1/fastq/DRR185/DRR185769/DRR185769_1.fastq.gz"

if command -v sha256sum >/dev/null 2>&1; then
  sha256_command=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  sha256_command=(shasum -a 256)
else
  echo "fastq: sha256sum or shasum is required" >&2
  exit 1
fi

sha256_of() {
  "${sha256_command[@]}" "$1" | cut -d' ' -f1
}

mkdir -p "$data_dir"
if [ -f "$dest" ] && [ "$(sha256_of "$dest")" = "$expected" ]; then
  echo "fastq: $dest"
  exit 0
fi

gzip_tmp="$dest.gz.download.$$"
fastq_tmp="$dest.download.$$"
trap 'rm -f "$gzip_tmp" "$fastq_tmp"' EXIT
curl -4 -fsSL --retry 5 --retry-delay 5 --retry-all-errors --connect-timeout 15 --max-time 180 "$url" -o "$gzip_tmp"
gzip -dc "$gzip_tmp" > "$fastq_tmp"
rm -f "$gzip_tmp"
actual="$(sha256_of "$fastq_tmp")"
if [ "$actual" != "$expected" ]; then
  echo "fastq: checksum mismatch: $actual" >&2
  exit 1
fi
mv "$fastq_tmp" "$dest"
trap - EXIT
echo "fastq: $dest"

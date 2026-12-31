#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
dest="$data_dir/DRR185769_1.fastq"
expected="b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68"
url="https://ftp.sra.ebi.ac.uk/vol1/fastq/DRR185/DRR185769/DRR185769_1.fastq.gz"

mkdir -p "$data_dir"
if [ -f "$dest" ] && [ "$(sha256sum "$dest" | cut -d' ' -f1)" = "$expected" ]; then
  echo "fastq: $dest"
  exit 0
fi

gzip_tmp="$dest.gz.download.$$"
fastq_tmp="$dest.download.$$"
trap 'rm -f "$gzip_tmp" "$fastq_tmp"' EXIT
curl -4 -fsSL --retry 5 --retry-delay 5 --retry-all-errors --connect-timeout 15 --max-time 180 "$url" -o "$gzip_tmp"
gzip -dc "$gzip_tmp" > "$fastq_tmp"
actual="$(sha256sum "$fastq_tmp" | cut -d' ' -f1)"
if [ "$actual" != "$expected" ]; then
  echo "fastq: checksum mismatch: $actual" >&2
  exit 1
fi
mv "$fastq_tmp" "$dest"
trap - EXIT
echo "fastq: $dest"

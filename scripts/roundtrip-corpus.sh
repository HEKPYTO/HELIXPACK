#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="${HELIXPACK_BIN:-$repo_root/target/debug/helixpack}"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
if [ ! -x "$bin" ]; then
  echo "roundtrip: missing binary $bin" >&2
  exit 1
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

printf '>seq1 description\nACGTRYSWKMBDHVNacgtryswkmbdhvn-.\r\nACGTACGT\n\n>empty\n>seq3\nacgtryswkmbdhvn\n' > "$tmp/iupac.fa"
printf '@r1\nACGTRYNacgt\n+\nIIIII#IIII\n@r2\nACGT\n-\n!!!!\n' > "$tmp/synthetic.fq"
i=0
while [ "$i" -le 255 ]; do
  printf "\\$(printf '%03o' "$i")"
  i=$((i + 1))
done > "$tmp/bytes.bin"

corpus=("$tmp/iupac.fa" "$tmp/synthetic.fq" "$tmp/bytes.bin")
if [ -f "$data_dir/NC_000913.3.fa" ]; then
  corpus+=("$data_dir/NC_000913.3.fa")
fi
if [ -f "$data_dir/DRR185769_1.fastq" ]; then
  corpus+=("$data_dir/DRR185769_1.fastq")
fi

for input in "${corpus[@]}"; do
  name="$(basename "$input")"
  archive="$tmp/$name.hlx"
  out="$tmp/$name.out"
  "$bin" compress -o "$archive" "$input"
  "$bin" test "$archive" > /dev/null
  "$bin" list "$archive" > /dev/null
  "$bin" decompress -o "$out" "$archive"
  cmp "$input" "$out"
  "$bin" compress -t 1 -o "$tmp/$name.t1.hlx" "$input"
  "$bin" compress -t 4 -o "$tmp/$name.t4.hlx" "$input"
  cmp "$tmp/$name.t1.hlx" "$tmp/$name.t4.hlx"

  size=$(wc -c < "$archive")
  if [ "$size" -gt 64 ]; then
    offset=$((size / 2))
    byte=$(od -A n -t u1 -j "$offset" -N 1 "$archive" | tr -d ' ')
    flipped=$((byte ^ 1))
    cp "$archive" "$tmp/$name.corrupt.hlx"
    printf "\\$(printf '%03o' "$flipped")" | dd of="$tmp/$name.corrupt.hlx" bs=1 seek="$offset" conv=notrunc 2>/dev/null
    if "$bin" test "$tmp/$name.corrupt.hlx" > /dev/null 2>&1; then
      echo "roundtrip: corrupt archive passed test for $name" >&2
      exit 1
    fi
    bad="$tmp/$name.bad.out"
    if "$bin" decompress -o "$bad" "$tmp/$name.corrupt.hlx" > /dev/null 2>&1; then
      echo "roundtrip: corrupt archive decompressed for $name" >&2
      exit 1
    fi
    if [ -e "$bad" ]; then
      echo "roundtrip: partial output left for $name" >&2
      exit 1
    fi
  fi

  trunc="$tmp/$name.truncated.hlx"
  head -c $((size - 1)) "$archive" > "$trunc"
  if "$bin" test "$trunc" > /dev/null 2>&1; then
    echo "roundtrip: truncated archive passed test for $name" >&2
    exit 1
  fi
  echo "roundtrip: ok $name archive=$size bytes"
done

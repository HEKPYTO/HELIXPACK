#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="${HELIXPACK_BIN:-$repo_root/target/debug/helixpack}"
if [ ! -x "$bin" ]; then
  echo "determinism: missing binary $bin" >&2
  exit 1
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

{
  printf '>synthetic\n'
  awk 'BEGIN { for (i = 0; i < 140000; i++) print "ACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT" }'
} > "$tmp/input.fa"

"$bin" compress -t 1 -o "$tmp/out.1.hlx" "$tmp/input.fa"
"$bin" compress -t 4 -o "$tmp/out.4.hlx" "$tmp/input.fa"
"$bin" compress -t 8 -o "$tmp/out.8.hlx" "$tmp/input.fa"
cmp "$tmp/out.1.hlx" "$tmp/out.4.hlx"
cmp "$tmp/out.1.hlx" "$tmp/out.8.hlx"
"$bin" test "$tmp/out.1.hlx" > /dev/null
"$bin" decompress -o "$tmp/restored.fa" "$tmp/out.1.hlx"
cmp "$tmp/input.fa" "$tmp/restored.fa"
echo "determinism: ok"

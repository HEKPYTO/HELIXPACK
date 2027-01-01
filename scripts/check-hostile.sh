#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ "$(uname -s)" != "Linux" ]; then
  echo "hostile: requires Linux" >&2
  exit 1
fi
cargo build --release --locked --manifest-path "$repo_root/Cargo.toml" > /dev/null
bin="$repo_root/target/release/helixpack"
if [ ! -x "$bin" ]; then
  echo "hostile: missing release binary $bin" >&2
  exit 1
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
work="$tmp/work"
mkdir -p "$work"

emit_u32_le() {
  local value="$1" index byte
  for index in 0 1 2 3; do
    byte=$((value & 0xff))
    printf '%b' "\\x$(printf '%02x' "$byte")"
    value=$((value >> 8))
  done
}

emit_u64_le() {
  local value="$1" index byte
  for index in 0 1 2 3 4 5 6 7; do
    byte=$((value & 0xff))
    printf '%b' "\\x$(printf '%02x' "$byte")"
    value=$((value >> 8))
  done
}

emit_zeroes() {
  local count="$1" index
  for ((index = 0; index < count; index++)); do
    printf '%b' '\x00'
  done
}

hostile="$work/hostile.hlx"
file_len=320000108
footer_offset=$((file_len - 84))
footer="$work/footer.bin"
{
  printf '%b' 'HLXPEND\000'
  emit_u32_le 0
  emit_u64_le 24
  emit_u64_le 10000000
  emit_u64_le "$footer_offset"
  emit_u64_le 0
  emit_u64_le 0
  emit_zeroes 32
} > "$footer"
truncate -s "$file_len" "$hostile"
dd if="$footer" of="$hostile" bs=1 seek="$footer_offset" conv=notrunc status=none

oversized="$work/oversized.fa"
printf '>s\n' > "$oversized"
truncate -s $((3 + 100 * 1024 * 1024)) "$oversized"

check_error() {
  local file="$1" expected="$2"
  if grep -Eq 'panicked|memory allocation of|SIGABRT|Aborted|core dumped' "$file"; then
    echo "hostile: forbidden failure output" >&2
    cat "$file" >&2
    exit 1
  fi
  if ! grep -Fq "helixpack: invalid archive layout: $expected" "$file"; then
    echo "hostile: missing typed error: $expected" >&2
    cat "$file" >&2
    exit 1
  fi
}

check_no_temp() {
  local leftover
  leftover="$(find "$work" -maxdepth 1 -name '.out.hlx.tmp.*' -print)"
  if [ -n "$leftover" ]; then
    echo "hostile: temporary output left behind: $leftover" >&2
    exit 1
  fi
}

status=0
(
  ulimit -v 60000
  exec "$bin" info "$hostile"
) > "$work/info.out" 2> "$work/info.err" || status=$?
if [ "$status" -ne 1 ]; then
  echo "hostile: info exit status $status" >&2
  cat "$work/info.err" >&2
  exit 1
fi
check_error "$work/info.err" "metadata exceeds resource limit"

status=0
(
  ulimit -v 60000
  exec "$bin" compress -o "$work/out.hlx" "$oversized"
) > "$work/compress.out" 2> "$work/compress.err" || status=$?
if [ "$status" -ne 1 ]; then
  echo "hostile: compress exit status $status" >&2
  cat "$work/compress.err" >&2
  exit 1
fi
check_error "$work/compress.err" "input line exceeds resource limit"
if [ -e "$work/out.hlx" ]; then
  echo "hostile: output created for rejected input" >&2
  exit 1
fi
check_no_temp

printf 'keep-me\n' > "$work/out.hlx"
status=0
(
  ulimit -v 60000
  exec "$bin" compress -o "$work/out.hlx" "$oversized"
) > "$work/compress2.out" 2> "$work/compress2.err" || status=$?
if [ "$status" -ne 1 ]; then
  echo "hostile: replace compress exit status $status" >&2
  cat "$work/compress2.err" >&2
  exit 1
fi
check_error "$work/compress2.err" "input line exceeds resource limit"
if [ "$(cat "$work/out.hlx")" != "keep-me" ]; then
  echo "hostile: existing output was replaced" >&2
  exit 1
fi
check_no_temp

small="$work/small.fa"
printf '>s\nACGTACGT\n' > "$small"
"$bin" compress -o "$work/small.hlx" "$small"
"$bin" decompress -o "$work/small.out" "$work/small.hlx"
cmp "$small" "$work/small.out"
echo "hostile: ok"

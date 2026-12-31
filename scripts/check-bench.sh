#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
baseline="$repo_root/benches/baseline.json"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
input="$data_dir/NC_000913.3.fa"
expected_sha="6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7"
threads="${BENCH_THREADS:-4}"
runs="${BENCH_RUNS:-5}"
strict_time="${BENCH_STRICT_TIME:-0}"

if [ ! -f "$baseline" ]; then
  echo "bench-check: missing $baseline" >&2
  exit 1
fi
if [ ! -f "$input" ]; then
  "$repo_root/scripts/fetch-ecoli.sh" > /dev/null
fi
input_sha="$(sha256sum "$input" | cut -d' ' -f1)"
if [ "$input_sha" != "$expected_sha" ]; then
  echo "bench-check: input checksum mismatch: $input_sha" >&2
  exit 1
fi

cargo build --release --locked --manifest-path "$repo_root/Cargo.toml" > /dev/null
helix_bin="${HELIXPACK_BIN:-$repo_root/target/release/helixpack}"
out_dir="$(mktemp -d)"
trap 'rm -rf "$out_dir"' EXIT

field() {
  local block="$1"
  local key="$2"
  printf '%s\n' "$block" | sed -n "s/.*\"$key\": \([0-9]*\).*/\1/p" | head -1
}

helix_block="$(awk '/"helixpack": \{/,/\}/' "$baseline")"
genz_block="$(awk '/"genz": \{/,/\}/' "$baseline")"
zstd_block="$(awk '/"zstd": \{/,/\}/' "$baseline")"
base_size="$(field "$helix_block" archive_bytes)"
base_compress="$(field "$helix_block" compress_ms)"
base_decompress="$(field "$helix_block" decompress_ms)"
genz_size="$(field "$genz_block" archive_bytes)"
zstd_size="$(field "$zstd_block" archive_bytes)"
base_cpu="$(sed -n 's/.*"cpu": "//p' "$baseline" | head -1 | sed 's/",\?$//')"
current_cpu="$(awk -F': ' '/model name/ { print $2; exit }' /proc/cpuinfo)"

best_ms() {
  local best=""
  local start end elapsed
  for _ in $(seq 1 "$runs"); do
    start=$(date +%s%N)
    "$@" > /dev/null
    end=$(date +%s%N)
    elapsed=$(( (end - start) / 1000000 ))
    if [ -z "$best" ] || [ "$elapsed" -lt "$best" ]; then
      best="$elapsed"
    fi
  done
  echo "$best"
}

do_compress() {
  "$helix_bin" compress -t "$threads" -o "$out_dir/bench.hlx" "$input"
}
do_decompress() {
  "$helix_bin" decompress -o "$out_dir/bench.out" "$out_dir/bench.hlx"
}

compress_ms="$(best_ms do_compress)"
decompress_ms="$(best_ms do_decompress)"
size="$(wc -c < "$out_dir/bench.hlx")"
cmp "$input" "$out_dir/bench.out"

if [ "$size" -gt $(( zstd_size )) ]; then
  echo "bench-check: archive $size bytes is larger than zstd $zstd_size bytes" >&2
  exit 1
fi
if [ -n "$genz_size" ] && [ "$size" -gt "$genz_size" ]; then
  echo "bench-check: archive $size bytes is larger than GenZ $genz_size bytes" >&2
  exit 1
fi
if [ "$size" -gt $(( base_size * 105 / 100 )) ]; then
  echo "bench-check: archive size regression: $size vs baseline $base_size" >&2
  exit 1
fi

if [ "$current_cpu" = "$base_cpu" ]; then
  compress_limit=$(( base_compress * 105 / 100 ))
  decompress_limit=$(( base_decompress * 105 / 100 ))
  if [ "$strict_time" = "1" ]; then
    attempts=1
    while [ "$compress_ms" -gt "$compress_limit" ] || [ "$decompress_ms" -gt "$decompress_limit" ]; do
      if [ "$attempts" -ge 5 ]; then
        echo "bench-check: time regression: compress ${compress_ms}ms vs baseline ${base_compress}ms, decompress ${decompress_ms}ms vs baseline ${base_decompress}ms" >&2
        exit 1
      fi
      attempts=$(( attempts + 1 ))
      compress_ms="$(best_ms do_compress)"
      decompress_ms="$(best_ms do_decompress)"
    done
  fi
  time_status="time measured against baseline on matching cpu: compress ${compress_ms}ms/${base_compress}ms decompress ${decompress_ms}ms/${base_decompress}ms"
else
  time_status="time check skipped: cpu differs from baseline"
fi
echo "bench-check: ok archive=$size baseline=$base_size $time_status"

#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
baseline="$repo_root/benches/baseline.json"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
threads="${BENCH_THREADS:-4}"
runs="${BENCH_RUNS:-5}"
strict_time="${BENCH_STRICT_TIME:-0}"

if [ ! -f "$baseline" ]; then
  echo "bench-check: missing $baseline" >&2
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

dataset_results() {
  local key="$1"
  awk -v key="$key" '
    /^  "results": \{/ { results = 1 }
    results && $0 ~ "^    \"" key "\": \\{$" { inside = 1 }
    inside { print }
    inside && /^    \}/ { exit }
  ' "$baseline"
}

tool_block() {
  local block="$1"
  local key="$2"
  printf '%s\n' "$block" | awk -v key="$key" '
    $0 ~ "^      \"" key "\": \\{$" { inside = 1 }
    inside { print }
    inside && /^      \}/ { exit }
  '
}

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

cur_input=""
do_compress() {
  "$helix_bin" compress -t "$threads" -o "$out_dir/bench.hlx" "$cur_input"
}
do_decompress() {
  "$helix_bin" decompress -o "$out_dir/bench.out" "$out_dir/bench.hlx"
}

check_dataset() {
  local key="$1"
  local file="$2"
  local expected_sha="$3"
  local fetch_script="$4"
  local enforce_leaders="$5"
  local input="$data_dir/$file"

  if [ ! -f "$input" ]; then
    "$repo_root/scripts/$fetch_script" > /dev/null
  fi
  local input_sha
  input_sha="$(sha256sum "$input" | cut -d' ' -f1)"
  if [ "$input_sha" != "$expected_sha" ]; then
    echo "bench-check: $key input checksum mismatch: $input_sha" >&2
    exit 1
  fi

  local results_block helix_block genz_block zstd_block
  results_block="$(dataset_results "$key")"
  helix_block="$(tool_block "$results_block" helixpack)"
  genz_block="$(tool_block "$results_block" genz)"
  zstd_block="$(tool_block "$results_block" zstd)"
  local base_size base_compress base_decompress genz_size zstd_size
  base_size="$(field "$helix_block" archive_bytes)"
  base_compress="$(field "$helix_block" compress_ms)"
  base_decompress="$(field "$helix_block" decompress_ms)"
  genz_size="$(field "$genz_block" archive_bytes)"
  zstd_size="$(field "$zstd_block" archive_bytes)"
  if [ -z "$base_size" ] || [ -z "$zstd_size" ]; then
    echo "bench-check: missing baseline results for $key" >&2
    exit 1
  fi

  cur_input="$input"
  local compress_ms decompress_ms size
  compress_ms="$(best_ms do_compress)"
  decompress_ms="$(best_ms do_decompress)"
  size="$(wc -c < "$out_dir/bench.hlx")"
  cmp "$input" "$out_dir/bench.out"

  if [ "$enforce_leaders" = "1" ] && [ "$size" -gt $(( zstd_size )) ]; then
    echo "bench-check: $key archive $size bytes is larger than zstd $zstd_size bytes" >&2
    exit 1
  fi
  if [ "$enforce_leaders" = "1" ] && [ -n "$genz_size" ] && [ "$size" -gt "$genz_size" ]; then
    echo "bench-check: $key archive $size bytes is larger than GenZ $genz_size bytes" >&2
    exit 1
  fi
  if [ "$size" -gt $(( base_size * 105 / 100 )) ]; then
    echo "bench-check: $key archive size regression: $size vs baseline $base_size" >&2
    exit 1
  fi

  local time_status
  if [ "$current_cpu" = "$base_cpu" ]; then
    local compress_limit decompress_limit
    compress_limit=$(( base_compress * 105 / 100 ))
    decompress_limit=$(( base_decompress * 105 / 100 ))
    if [ "$strict_time" = "1" ]; then
      local attempts=1
      while [ "$compress_ms" -gt "$compress_limit" ] || [ "$decompress_ms" -gt "$decompress_limit" ]; do
        if [ "$attempts" -ge 5 ]; then
          echo "bench-check: $key time regression: compress ${compress_ms}ms vs baseline ${base_compress}ms, decompress ${decompress_ms}ms vs baseline ${base_decompress}ms" >&2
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
  echo "bench-check: $key ok archive=$size baseline=$base_size zstd=$zstd_size genz=$genz_size $time_status"
}

check_dataset ecoli "NC_000913.3.fa" "6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7" "fetch-ecoli.sh" 1
check_dataset fastq "DRR185769_1.fastq" "b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68" "fetch-fastq.sh" 0

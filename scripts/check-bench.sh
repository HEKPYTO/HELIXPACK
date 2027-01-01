#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
baseline="$repo_root/benches/baseline.json"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
runs="${BENCH_RUNS:-5}"
strict_time="${BENCH_STRICT_TIME:-0}"

if [ ! -f "$baseline" ]; then
  echo "bench-check: missing $baseline" >&2
  exit 1
fi

multi_threads="$(awk '/^  "helixpack_multi_threads": / { value = $2; sub(/,$/, "", value); print value; exit }' "$baseline")"
if [ -z "$multi_threads" ]; then
  echo "bench-check: missing helixpack_multi_threads in $baseline" >&2
  exit 1
fi
if [ "$multi_threads" -lt 1 ] || [ "$multi_threads" -gt 256 ]; then
  echo "bench-check: invalid helixpack_multi_threads: $multi_threads" >&2
  exit 1
fi

now_ms() {
  if [ -n "${EPOCHREALTIME:-}" ]; then
    local micros="${EPOCHREALTIME//[.,]/}"
    echo $(( 10#$micros / 1000 ))
    return
  fi
  if command -v perl > /dev/null 2>&1; then
    perl -MTime::HiRes=time -e 'printf "%d\n", time() * 1000'
    return
  fi
  local ns
  ns="$(date +%s%N 2>/dev/null || true)"
  case "$ns" in
    ''|*[!0-9]*) echo $(( $(date +%s) * 1000 )) ;;
    *) echo $(( 10#$ns / 1000000 )) ;;
  esac
}

sha256_file() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  elif command -v shasum > /dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{ print $1 }'
  else
    echo "bench-check: missing sha256sum or shasum" >&2
    exit 1
  fi
}

detect_cpu() {
  local value=""
  if [ -r /proc/cpuinfo ]; then
    value="$(awk -F': ' '/model name/ { print $2; exit }' /proc/cpuinfo)"
  fi
  if [ -z "$value" ] && command -v sysctl > /dev/null 2>&1; then
    value="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || true)"
    if [ -z "$value" ]; then
      value="$(sysctl -n hw.model 2>/dev/null || true)"
    fi
  fi
  printf '%s\n' "$value"
}

cargo build --release --locked --manifest-path "$repo_root/Cargo.toml" > /dev/null
helix_bin="${HELIXPACK_BIN:-$repo_root/target/release/helixpack}"
out_dir="$(mktemp -d)"
trap 'rm -rf "$out_dir"' EXIT

field() {
  local block="$1"
  local key="$2"
  printf '%s\n' "$block" | sed -n "s/.*\"$key\": \([0-9][0-9.]*\).*/\1/p" | head -1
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

dataset_commands() {
  local key="$1"
  awk -v key="$key" '
    /^  "commands": \{/ { commands = 1 }
    commands && $0 ~ "^    \"" key "\": \\{$" { inside = 1 }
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

base_cpu="$(awk '/^  "cpu": / { line = $0; sub(/^  "cpu": "/, "", line); sub(/",$/, "", line); print line; exit }' "$baseline")"
current_cpu="$(detect_cpu)"

best_ms() {
  local best=""
  local start end elapsed
  for _ in $(seq 1 "$runs"); do
    start="$(now_ms)"
    "$@" > /dev/null
    end="$(now_ms)"
    elapsed=$(( end - start ))
    if [ -z "$best" ] || [ "$elapsed" -lt "$best" ]; then
      best="$elapsed"
    fi
  done
  echo "$best"
}

cur_input=""
do_compress() {
  "$helix_bin" compress -t 1 -o "$out_dir/bench.hlx" "$cur_input"
}
do_decompress() {
  "$helix_bin" decompress -o "$out_dir/bench.out" "$out_dir/bench.hlx"
}
do_compress_multi() {
  "$helix_bin" compress -t "$multi_threads" -o "$out_dir/bench-multi.hlx" "$cur_input"
}
do_decompress_multi() {
  "$helix_bin" decompress -o "$out_dir/bench-multi.out" "$out_dir/bench-multi.hlx"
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
  input_sha="$(sha256_file "$input")"
  if [ "$input_sha" != "$expected_sha" ]; then
    echo "bench-check: $key input checksum mismatch: $input_sha" >&2
    exit 1
  fi

  local results_block helix_block multi_block genz_block zstd_block commands_block
  results_block="$(dataset_results "$key")"
  helix_block="$(tool_block "$results_block" helixpack)"
  multi_block="$(tool_block "$results_block" helixpack_multi)"
  genz_block="$(tool_block "$results_block" genz)"
  zstd_block="$(tool_block "$results_block" zstd)"
  if [ -z "$multi_block" ]; then
    echo "bench-check: missing helixpack_multi baseline results for $key" >&2
    exit 1
  fi
  commands_block="$(dataset_commands "$key")"
  if [ -z "$commands_block" ] || ! printf '%s\n' "$commands_block" | awk '/"helixpack_compress_multi":/ { found = 1 } END { exit !found }'; then
    echo "bench-check: missing helixpack_compress_multi baseline command for $key" >&2
    exit 1
  fi
  local base_size base_compress base_decompress genz_size zstd_size
  base_size="$(field "$helix_block" archive_bytes)"
  base_compress="$(field "$helix_block" compress_ms)"
  base_decompress="$(field "$helix_block" decompress_ms)"
  genz_size="$(field "$genz_block" archive_bytes)"
  zstd_size="$(field "$zstd_block" archive_bytes)"
  if [ -z "$base_size" ] || [ -z "$base_compress" ] || [ -z "$base_decompress" ] || [ -z "$zstd_size" ]; then
    echo "bench-check: missing baseline results for $key" >&2
    exit 1
  fi
  local base_multi_threads base_multi_size base_multi_ratio base_multi_compress base_multi_decompress
  base_multi_threads="$(field "$multi_block" threads)"
  base_multi_size="$(field "$multi_block" archive_bytes)"
  base_multi_ratio="$(field "$multi_block" ratio)"
  base_multi_compress="$(field "$multi_block" compress_ms)"
  base_multi_decompress="$(field "$multi_block" decompress_ms)"
  if [ -z "$base_multi_threads" ] || [ -z "$base_multi_size" ] || [ -z "$base_multi_ratio" ] || [ -z "$base_multi_compress" ] || [ -z "$base_multi_decompress" ]; then
    echo "bench-check: incomplete helixpack_multi baseline results for $key" >&2
    exit 1
  fi
  if [ "$base_multi_threads" != "$multi_threads" ]; then
    echo "bench-check: $key helixpack_multi threads $base_multi_threads differ from helixpack_multi_threads $multi_threads" >&2
    exit 1
  fi

  cur_input="$input"
  local compress_ms decompress_ms size
  compress_ms="$(best_ms do_compress)"
  decompress_ms="$(best_ms do_decompress)"
  size="$(wc -c < "$out_dir/bench.hlx")"
  local multi_compress_ms multi_decompress_ms multi_size
  multi_compress_ms="$(best_ms do_compress_multi)"
  multi_decompress_ms="$(best_ms do_decompress_multi)"
  multi_size="$(wc -c < "$out_dir/bench-multi.hlx")"

  if ! cmp "$out_dir/bench.hlx" "$out_dir/bench-multi.hlx"; then
    echo "bench-check: $key multi-thread archive differs from single-thread archive" >&2
    exit 1
  fi
  cmp "$input" "$out_dir/bench.out"
  cmp "$input" "$out_dir/bench-multi.out"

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
  if [ "$multi_size" -gt $(( base_multi_size * 105 / 100 )) ]; then
    echo "bench-check: $key multi-thread archive size regression: $multi_size vs baseline $base_multi_size" >&2
    exit 1
  fi

  local time_status
  if [ "$current_cpu" = "$base_cpu" ]; then
    local compress_limit decompress_limit multi_compress_limit multi_decompress_limit
    compress_limit=$(( base_compress * 105 / 100 ))
    decompress_limit=$(( base_decompress * 105 / 100 ))
    multi_compress_limit=$(( base_multi_compress * 105 / 100 ))
    multi_decompress_limit=$(( base_multi_decompress * 105 / 100 ))
    if [ "$strict_time" = "1" ]; then
      local attempts=1
      while [ "$compress_ms" -gt "$compress_limit" ] || [ "$decompress_ms" -gt "$decompress_limit" ] || [ "$multi_compress_ms" -gt "$multi_compress_limit" ] || [ "$multi_decompress_ms" -gt "$multi_decompress_limit" ]; do
        if [ "$attempts" -ge 5 ]; then
          echo "bench-check: $key time regression: compress ${compress_ms}ms vs baseline ${base_compress}ms, decompress ${decompress_ms}ms vs baseline ${base_decompress}ms, multi_compress ${multi_compress_ms}ms vs baseline ${base_multi_compress}ms, multi_decompress ${multi_decompress_ms}ms vs baseline ${base_multi_decompress}ms" >&2
          exit 1
        fi
        attempts=$(( attempts + 1 ))
        compress_ms="$(best_ms do_compress)"
        decompress_ms="$(best_ms do_decompress)"
        multi_compress_ms="$(best_ms do_compress_multi)"
        multi_decompress_ms="$(best_ms do_decompress_multi)"
      done
    fi
    time_status="time measured against baseline on matching cpu: compress ${compress_ms}ms/${base_compress}ms decompress ${decompress_ms}ms/${base_decompress}ms multi_compress ${multi_compress_ms}ms/${base_multi_compress}ms multi_decompress ${multi_decompress_ms}ms/${base_multi_decompress}ms"
  else
    time_status="time check skipped: cpu differs from baseline compress ${compress_ms}ms multi_compress ${multi_compress_ms}ms"
  fi
  echo "bench-check: $key ok archive=$size baseline=$base_size zstd=$zstd_size genz=$genz_size multi_threads=$multi_threads multi_archive=$multi_size multi_baseline=$base_multi_size archive_identical=yes $time_status"
}

check_dataset ecoli "NC_000913.3.fa" "6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7" "fetch-ecoli.sh" 1
check_dataset fastq "DRR185769_1.fastq" "b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68" "fetch-fastq.sh" 0

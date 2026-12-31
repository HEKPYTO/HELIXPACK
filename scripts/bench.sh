#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
input="$data_dir/NC_000913.3.fa"
expected_sha="6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7"
threads="${BENCH_THREADS:-4}"
runs="${BENCH_RUNS:-5}"
out_dir="$(mktemp -d)"
baseline="$repo_root/benches/baseline.json"
baseline_tmp="$baseline.tmp.$$"
trap 'rm -rf "$out_dir"; rm -f "$baseline_tmp"' EXIT

if [ ! -f "$input" ]; then
  "$repo_root/scripts/fetch-ecoli.sh" > /dev/null
fi
input_sha="$(sha256sum "$input" | cut -d' ' -f1)"
if [ "$input_sha" != "$expected_sha" ]; then
  echo "bench: input checksum mismatch: $input_sha" >&2
  exit 1
fi
input_bytes="$(wc -c < "$input")"

cargo build --release --locked --manifest-path "$repo_root/Cargo.toml" > /dev/null
helix_bin="${HELIXPACK_BIN:-$repo_root/target/release/helixpack}"

genz_work="${GENZ_WORK:-${XDG_CACHE_HOME:-$HOME/.cache}/helixpack-genz-reference}"
if [ ! -x "$genz_work/genz" ]; then
  if [ ! -d "$genz_work/.git" ]; then
    git clone -q https://github.com/ALSER-Lab/GenZ "$genz_work"
  fi
  git -C "$genz_work" checkout -q 6247e39
  make -C "$genz_work" -s
fi
genz_bin="$genz_work/genz"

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

do_helix_compress() {
  "$helix_bin" compress -t "$threads" -o "$out_dir/helixpack.hlx" "$input"
}
do_helix_decompress() {
  "$helix_bin" decompress -o "$out_dir/helixpack.out" "$out_dir/helixpack.hlx"
}
do_gzip_compress() {
  gzip -9 -c "$input" > "$out_dir/gzip.gz"
}
do_gzip_decompress() {
  gzip -dc "$out_dir/gzip.gz" > "$out_dir/gzip.out"
}
do_zstd_compress() {
  zstd -19 -q -c "$input" > "$out_dir/zstd.zst"
}
do_zstd_decompress() {
  zstd -dq -c "$out_dir/zstd.zst" > "$out_dir/zstd.out"
}
do_genz_compress() {
  "$genz_bin" compress --checksum -f -t "$threads" -o "$out_dir/genz.genz" "$input"
}
do_genz_decompress() {
  "$genz_bin" decompress -f -o "$out_dir/genz.out" "$out_dir/genz.genz"
}

helix_compress_ms="$(best_ms do_helix_compress)"
helix_decompress_ms="$(best_ms do_helix_decompress)"
gzip_compress_ms="$(best_ms do_gzip_compress)"
gzip_decompress_ms="$(best_ms do_gzip_decompress)"
zstd_compress_ms="$(best_ms do_zstd_compress)"
zstd_decompress_ms="$(best_ms do_zstd_decompress)"
genz_compress_ms="$(best_ms do_genz_compress)"
genz_decompress_ms="$(best_ms do_genz_decompress)"

helix_bytes="$(wc -c < "$out_dir/helixpack.hlx")"
gzip_bytes="$(wc -c < "$out_dir/gzip.gz")"
zstd_bytes="$(wc -c < "$out_dir/zstd.zst")"
genz_bytes="$(wc -c < "$out_dir/genz.genz")"

cmp "$input" "$out_dir/helixpack.out"
cmp "$input" "$out_dir/gzip.out"
cmp "$input" "$out_dir/zstd.out"
cmp "$input" "$out_dir/genz.out"

ratio() {
  awk -v input="$input_bytes" -v size="$1" 'BEGIN { printf "%.4f", input / size }'
}

cpu="$(awk -F': ' '/model name/ { print $2; exit }' /proc/cpuinfo | sed 's/"/\\"/g')"
ram_bytes="$(( $(awk '/MemTotal/ { print $2 }' /proc/meminfo) * 1024 ))"

mkdir -p "$repo_root/benches"
cat > "$baseline_tmp" <<EOF
{
  "cpu": "$cpu",
  "ram_bytes": $ram_bytes,
  "threads": $threads,
  "runs": $runs,
  "input": {
    "accession": "NC_000913.3",
    "file": "NC_000913.3.fa",
    "bytes": $input_bytes,
    "sha256": "$input_sha"
  },
  "commands": {
    "helixpack_compress": "target/release/helixpack compress -t $threads -o helixpack.hlx NC_000913.3.fa",
    "helixpack_decompress": "target/release/helixpack decompress -o helixpack.out helixpack.hlx",
    "gzip_compress": "gzip -9 -c NC_000913.3.fa",
    "gzip_decompress": "gzip -dc gzip.gz",
    "zstd_compress": "zstd -19 -q -c NC_000913.3.fa",
    "zstd_decompress": "zstd -dq -c zstd.zst",
    "genz_compress": "genz compress --checksum -f -t $threads -o genz.genz NC_000913.3.fa",
    "genz_decompress": "genz decompress -f -o genz.out genz.genz"
  },
  "results": {
    "helixpack": {
      "archive_bytes": $helix_bytes,
      "ratio": $(ratio "$helix_bytes"),
      "compress_ms": $helix_compress_ms,
      "decompress_ms": $helix_decompress_ms
    },
    "gzip": {
      "archive_bytes": $gzip_bytes,
      "ratio": $(ratio "$gzip_bytes"),
      "compress_ms": $gzip_compress_ms,
      "decompress_ms": $gzip_decompress_ms
    },
    "zstd": {
      "archive_bytes": $zstd_bytes,
      "ratio": $(ratio "$zstd_bytes"),
      "compress_ms": $zstd_compress_ms,
      "decompress_ms": $zstd_decompress_ms
    },
    "genz": {
      "archive_bytes": $genz_bytes,
      "ratio": $(ratio "$genz_bytes"),
      "compress_ms": $genz_compress_ms,
      "decompress_ms": $genz_decompress_ms
    }
  }
}
EOF
mv "$baseline_tmp" "$baseline"
trap 'rm -rf "$out_dir"' EXIT

echo "baseline: $baseline"
printf '| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |\n'
printf '|---|---|---|---|---|\n'
printf '| helixpack | %s | %s | %s | %s |\n' "$helix_bytes" "$(ratio "$helix_bytes")" "$helix_compress_ms" "$helix_decompress_ms"
printf '| gzip -9 | %s | %s | %s | %s |\n' "$gzip_bytes" "$(ratio "$gzip_bytes")" "$gzip_compress_ms" "$gzip_decompress_ms"
printf '| zstd -19 | %s | %s | %s | %s |\n' "$zstd_bytes" "$(ratio "$zstd_bytes")" "$zstd_compress_ms" "$zstd_decompress_ms"
printf '| GenZ checksum | %s | %s | %s | %s |\n' "$genz_bytes" "$(ratio "$genz_bytes")" "$genz_compress_ms" "$genz_decompress_ms"

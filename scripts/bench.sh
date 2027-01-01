#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_dir="${HELIXPACK_TEST_DATA_DIR:-$repo_root/target/test-data}"
helix_threads=1
multi_threads="${BENCH_HELIX_MULTI_THREADS:-4}"
genz_threads="${BENCH_GENZ_THREADS:-${BENCH_THREADS:-4}}"
runs="${BENCH_RUNS:-5}"
work_dir="$(mktemp -d)"
baseline="$repo_root/benches/baseline.json"
baseline_tmp="$baseline.tmp.$$"
trap 'rm -rf "$work_dir"; rm -f "$baseline_tmp"' EXIT

case "$multi_threads" in
  ''|*[!0-9]*)
    echo "bench: invalid BENCH_HELIX_MULTI_THREADS: $multi_threads" >&2
    exit 1
    ;;
esac
if [ "$multi_threads" -lt 1 ] || [ "$multi_threads" -gt 256 ]; then
  echo "bench: BENCH_HELIX_MULTI_THREADS must be between 1 and 256" >&2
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
    echo "bench: missing sha256sum or shasum" >&2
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

detect_ram_bytes() {
  if [ -r /proc/meminfo ]; then
    awk '/^MemTotal:/ { print $2 * 1024; exit }' /proc/meminfo
  elif command -v sysctl > /dev/null 2>&1; then
    sysctl -n hw.memsize
  fi
}

for tool in gzip zstd; do
  if ! command -v "$tool" > /dev/null; then
    echo "bench: missing $tool" >&2
    exit 1
  fi
done

gzip_version="$(gzip --version | awk 'NR == 1 { for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]/) { print $i; exit } }')"
zstd_version="$(zstd --version | sed -n 's/.*v\([0-9][0-9.]*\).*/\1/p')"
if [ -z "$gzip_version" ] || [ -z "$zstd_version" ]; then
  echo "bench: unable to determine gzip or zstd version" >&2
  exit 1
fi

if [ ! -f "$data_dir/NC_000913.3.fa" ]; then
  "$repo_root/scripts/fetch-ecoli.sh" > /dev/null
fi
if [ ! -f "$data_dir/DRR185769_1.fastq" ]; then
  "$repo_root/scripts/fetch-fastq.sh" > /dev/null
fi

cargo build --release --locked --manifest-path "$repo_root/Cargo.toml" > /dev/null
helix_bin="${HELIXPACK_BIN:-$repo_root/target/release/helixpack}"

genz_work="${GENZ_WORK:-${XDG_CACHE_HOME:-$HOME/.cache}/helixpack-genz-reference}"
genz_repository="https://github.com/ALSER-Lab/GenZ.git"
genz_commit="6247e3913b5ef039438caa7bf05ebfb1e073ac26"
if [ ! -x "$genz_work/genz" ] || [ "$(cat "$genz_work/commit" 2>/dev/null || true)" != "$genz_commit" ]; then
  github_dir="$(dirname "$genz_work")/genz-github"
  if [ ! -d "$github_dir/.git" ]; then
    git clone "$genz_repository" "$github_dir"
  fi
  git -C "$github_dir" checkout "$genz_commit"
  make -C "$github_dir" -s
  mkdir -p "$genz_work"
  cp "$github_dir/genz" "$genz_work/genz"
  printf '%s\n' "$genz_commit" > "$genz_work/commit"
fi
genz_bin="$genz_work/genz"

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
cur_dir=""

do_helix_compress() {
  "$helix_bin" compress -t "$helix_threads" -o "$cur_dir/helixpack.hlx" "$cur_input"
}
do_helix_multi_compress() {
  "$helix_bin" compress -t "$multi_threads" -o "$cur_dir/helixpack-multi.hlx" "$cur_input"
}
do_helix_decompress() {
  "$helix_bin" decompress -o "$cur_dir/helixpack.out" "$cur_dir/helixpack.hlx"
}
do_helix_multi_decompress() {
  "$helix_bin" decompress -o "$cur_dir/helixpack-multi.out" "$cur_dir/helixpack-multi.hlx"
}
do_gzip_compress() {
  gzip -9 -c "$cur_input" > "$cur_dir/gzip.gz"
}
do_gzip_decompress() {
  gzip -dc "$cur_dir/gzip.gz" > "$cur_dir/gzip.out"
}
do_zstd_compress() {
  zstd -19 -q -c "$cur_input" > "$cur_dir/zstd.zst"
}
do_zstd_decompress() {
  zstd -dq -c "$cur_dir/zstd.zst" > "$cur_dir/zstd.out"
}
do_genz_compress() {
  "$genz_bin" compress --checksum -f -t "$genz_threads" -o "$cur_dir/genz.genz" "$cur_input"
}
do_genz_decompress() {
  "$genz_bin" decompress -f -o "$cur_dir/genz.out" "$cur_dir/genz.genz"
}

ratio() {
  awk -v input="$1" -v size="$2" 'BEGIN { printf "%.4f", input / size }'
}

varint_bytes() {
  local n="$1"
  local bytes=1
  while [ "$n" -ge 128 ]; do
    bytes=$(( bytes + 1 ))
    n=$(( n / 128 ))
  done
  echo "$bytes"
}

declare -A in_bytes in_sha in_file in_accession
declare -A h_bytes h_ratio h_cms h_dms
declare -A hm_bytes hm_ratio hm_cms hm_dms
declare -A g_bytes g_ratio g_cms g_dms
declare -A z_bytes z_ratio z_cms z_dms
declare -A q_bytes q_ratio q_cms q_dms
raw_quality_bytes=""
rle_quality_bytes=""

run_dataset() {
  local key="$1"
  local file="$2"
  local accession="$3"
  local expected_sha="$4"
  local input="$data_dir/$file"
  local dir="$work_dir/$key"

  local input_sha
  input_sha="$(sha256_file "$input")"
  if [ "$input_sha" != "$expected_sha" ]; then
    echo "bench: $key checksum mismatch: $input_sha" >&2
    exit 1
  fi
  local input_bytes
  input_bytes="$(wc -c < "$input")"
  mkdir -p "$dir"
  cur_input="$input"
  cur_dir="$dir"

  local hc hd hcm hdm gc gd zc zd qc qd
  hc="$(best_ms do_helix_compress)"
  hd="$(best_ms do_helix_decompress)"
  hcm="$(best_ms do_helix_multi_compress)"
  hdm="$(best_ms do_helix_multi_decompress)"
  gc="$(best_ms do_gzip_compress)"
  gd="$(best_ms do_gzip_decompress)"
  zc="$(best_ms do_zstd_compress)"
  zd="$(best_ms do_zstd_decompress)"
  qc="$(best_ms do_genz_compress)"
  qd="$(best_ms do_genz_decompress)"

  local hb hmb gb zb qb
  hb="$(wc -c < "$dir/helixpack.hlx")"
  hmb="$(wc -c < "$dir/helixpack-multi.hlx")"
  gb="$(wc -c < "$dir/gzip.gz")"
  zb="$(wc -c < "$dir/zstd.zst")"
  qb="$(wc -c < "$dir/genz.genz")"

  if ! cmp "$dir/helixpack.hlx" "$dir/helixpack-multi.hlx"; then
    echo "bench: $key multi-thread archive differs from single-thread archive" >&2
    exit 1
  fi
  cmp "$input" "$dir/helixpack.out"
  cmp "$input" "$dir/helixpack-multi.out"
  cmp "$input" "$dir/gzip.out"
  cmp "$input" "$dir/zstd.out"
  cmp "$input" "$dir/genz.out"

  in_bytes["$key"]="$input_bytes"
  in_sha["$key"]="$input_sha"
  in_file["$key"]="$file"
  in_accession["$key"]="$accession"
  h_bytes["$key"]="$hb"
  h_ratio["$key"]="$(ratio "$input_bytes" "$hb")"
  h_cms["$key"]="$hc"
  h_dms["$key"]="$hd"
  hm_bytes["$key"]="$hmb"
  hm_ratio["$key"]="$(ratio "$input_bytes" "$hmb")"
  hm_cms["$key"]="$hcm"
  hm_dms["$key"]="$hdm"
  g_bytes["$key"]="$gb"
  g_ratio["$key"]="$(ratio "$input_bytes" "$gb")"
  g_cms["$key"]="$gc"
  g_dms["$key"]="$gd"
  z_bytes["$key"]="$zb"
  z_ratio["$key"]="$(ratio "$input_bytes" "$zb")"
  z_cms["$key"]="$zc"
  z_dms["$key"]="$zd"
  q_bytes["$key"]="$qb"
  q_ratio["$key"]="$(ratio "$input_bytes" "$qb")"
  q_cms["$key"]="$qc"
  q_dms["$key"]="$qd"

  if [ "$key" = "fastq" ]; then
    local candidates
    candidates="$(awk 'function vb(n, b) { b = 1; while (n >= 128) { b++; n = int(n / 128) } return b }
      NR % 4 == 0 {
        s = $0; sub(/\r$/, "", s); total += length(s);
        for (i = 1; i <= length(s); i++) {
          c = substr(s, i, 1);
          if (c == prev) { run++ } else { if (run > 0) rle += vb(run) + 1; prev = c; run = 1 }
        }
      }
      END { if (run > 0) rle += vb(run) + 1; printf "%d %d", total, rle }' "$input")"
    raw_quality_bytes="${candidates%% *}"
    rle_quality_bytes="${candidates##* }"
  fi

  echo "## $key"
  printf '| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |\n'
  printf '|---|---|---|---|---|\n'
  printf '| helixpack | %s | %s | %s | %s |\n' "$hb" "$(ratio "$input_bytes" "$hb")" "$hc" "$hd"
  printf '| gzip -9 | %s | %s | %s | %s |\n' "$gb" "$(ratio "$input_bytes" "$gb")" "$gc" "$gd"
  printf '| zstd -19 | %s | %s | %s | %s |\n' "$zb" "$(ratio "$input_bytes" "$zb")" "$zc" "$zd"
  printf '| GenZ checksum | %s | %s | %s | %s |\n' "$qb" "$(ratio "$input_bytes" "$qb")" "$qc" "$qd"
  echo
  echo "## $key helixpack thread scaling"
  printf '| Threads | Archive bytes | Ratio | Compress ms | Decompress ms |\n'
  printf '|---|---:|---:|---:|---:|\n'
  printf '| %s | %s | %s | %s | %s |\n' "$helix_threads" "$hb" "$(ratio "$input_bytes" "$hb")" "$hc" "$hd"
  printf '| %s | %s | %s | %s | %s |\n' "$multi_threads" "$hmb" "$(ratio "$input_bytes" "$hmb")" "$hcm" "$hdm"
  echo
}

run_dataset ecoli "NC_000913.3.fa" "NC_000913.3" "6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7"
run_dataset fastq "DRR185769_1.fastq" "DRR185769" "b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68"

cpu="$(detect_cpu | sed 's/"/\\"/g')"
ram_bytes="$(detect_ram_bytes)"
if [ -z "$cpu" ] || [ -z "$ram_bytes" ]; then
  echo "bench: unable to detect cpu or ram" >&2
  exit 1
fi

mkdir -p "$repo_root/benches"
cat > "$baseline_tmp" <<EOF
{
  "cpu": "$cpu",
  "ram_bytes": $ram_bytes,
  "helixpack_threads": $helix_threads,
  "helixpack_multi_threads": $multi_threads,
  "genz_threads": $genz_threads,
  "runs": $runs,
  "genz_repository": "$genz_repository",
  "genz_commit": "$genz_commit",
  "gzip_version": "$gzip_version",
  "zstd_version": "$zstd_version",
  "inputs": {
    "ecoli": {
      "accession": "${in_accession[ecoli]}",
      "file": "${in_file[ecoli]}",
      "bytes": ${in_bytes[ecoli]},
      "sha256": "${in_sha[ecoli]}"
    },
    "fastq": {
      "accession": "${in_accession[fastq]}",
      "file": "${in_file[fastq]}",
      "bytes": ${in_bytes[fastq]},
      "sha256": "${in_sha[fastq]}"
    }
  },
  "commands": {
    "ecoli": {
      "helixpack_compress": "target/release/helixpack compress -t $helix_threads -o helixpack.hlx ${in_file[ecoli]}",
      "helixpack_compress_multi": "target/release/helixpack compress -t $multi_threads -o helixpack-multi.hlx ${in_file[ecoli]}",
      "helixpack_decompress": "target/release/helixpack decompress -o helixpack.out helixpack.hlx",
      "helixpack_decompress_multi": "target/release/helixpack decompress -o helixpack-multi.out helixpack-multi.hlx",
      "gzip_compress": "gzip -9 -c ${in_file[ecoli]}",
      "gzip_decompress": "gzip -dc gzip.gz",
      "zstd_compress": "zstd -19 -q -c ${in_file[ecoli]}",
      "zstd_decompress": "zstd -dq -c zstd.zst",
      "genz_compress": "genz compress --checksum -f -t $genz_threads -o genz.genz ${in_file[ecoli]}",
      "genz_decompress": "genz decompress -f -o genz.out genz.genz"
    },
    "fastq": {
      "helixpack_compress": "target/release/helixpack compress -t $helix_threads -o helixpack.hlx ${in_file[fastq]}",
      "helixpack_compress_multi": "target/release/helixpack compress -t $multi_threads -o helixpack-multi.hlx ${in_file[fastq]}",
      "helixpack_decompress": "target/release/helixpack decompress -o helixpack.out helixpack.hlx",
      "helixpack_decompress_multi": "target/release/helixpack decompress -o helixpack-multi.out helixpack-multi.hlx",
      "gzip_compress": "gzip -9 -c ${in_file[fastq]}",
      "gzip_decompress": "gzip -dc gzip.gz",
      "zstd_compress": "zstd -19 -q -c ${in_file[fastq]}",
      "zstd_decompress": "zstd -dq -c zstd.zst",
      "genz_compress": "genz compress --checksum -f -t $genz_threads -o genz.genz ${in_file[fastq]}",
      "genz_decompress": "genz decompress -f -o genz.out genz.genz"
    }
  },
  "results": {
    "ecoli": {
      "helixpack": {
        "archive_bytes": ${h_bytes[ecoli]},
        "ratio": ${h_ratio[ecoli]},
        "compress_ms": ${h_cms[ecoli]},
        "decompress_ms": ${h_dms[ecoli]}
      },
      "helixpack_multi": {
        "threads": $multi_threads,
        "archive_bytes": ${hm_bytes[ecoli]},
        "ratio": ${hm_ratio[ecoli]},
        "compress_ms": ${hm_cms[ecoli]},
        "decompress_ms": ${hm_dms[ecoli]}
      },
      "gzip": {
        "archive_bytes": ${g_bytes[ecoli]},
        "ratio": ${g_ratio[ecoli]},
        "compress_ms": ${g_cms[ecoli]},
        "decompress_ms": ${g_dms[ecoli]}
      },
      "zstd": {
        "archive_bytes": ${z_bytes[ecoli]},
        "ratio": ${z_ratio[ecoli]},
        "compress_ms": ${z_cms[ecoli]},
        "decompress_ms": ${z_dms[ecoli]}
      },
      "genz": {
        "archive_bytes": ${q_bytes[ecoli]},
        "ratio": ${q_ratio[ecoli]},
        "compress_ms": ${q_cms[ecoli]},
        "decompress_ms": ${q_dms[ecoli]}
      }
    },
    "fastq": {
      "helixpack": {
        "archive_bytes": ${h_bytes[fastq]},
        "ratio": ${h_ratio[fastq]},
        "compress_ms": ${h_cms[fastq]},
        "decompress_ms": ${h_dms[fastq]}
      },
      "helixpack_multi": {
        "threads": $multi_threads,
        "archive_bytes": ${hm_bytes[fastq]},
        "ratio": ${hm_ratio[fastq]},
        "compress_ms": ${hm_cms[fastq]},
        "decompress_ms": ${hm_dms[fastq]}
      },
      "gzip": {
        "archive_bytes": ${g_bytes[fastq]},
        "ratio": ${g_ratio[fastq]},
        "compress_ms": ${g_cms[fastq]},
        "decompress_ms": ${g_dms[fastq]}
      },
      "zstd": {
        "archive_bytes": ${z_bytes[fastq]},
        "ratio": ${z_ratio[fastq]},
        "compress_ms": ${z_cms[fastq]},
        "decompress_ms": ${z_dms[fastq]}
      },
      "genz": {
        "archive_bytes": ${q_bytes[fastq]},
        "ratio": ${q_ratio[fastq]},
        "compress_ms": ${q_cms[fastq]},
        "decompress_ms": ${q_dms[fastq]}
      },
      "quality_candidates": {
        "raw_quality_bytes": $raw_quality_bytes,
        "rle_quality_bytes": $rle_quality_bytes
      }
    }
  }
}
EOF
mv "$baseline_tmp" "$baseline"
trap 'rm -rf "$work_dir"' EXIT

echo "baseline: $baseline"

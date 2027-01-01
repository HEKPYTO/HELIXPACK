#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
seconds="${FUZZ_SECONDS:-10}"
corpus="$repo_root/fuzz/corpus"

mkdir -p \
  "$corpus/container_parser" \
  "$corpus/block_decoder" \
  "$corpus/record_index" \
  "$corpus/cli_args" \
  "$corpus/archive_writer"

cp "$repo_root/tests/vectors/iupac.fa.hlx" "$corpus/container_parser/iupac.fa.hlx"
cp "$repo_root/tests/vectors/mini.fq.hlx" "$corpus/container_parser/mini.fq.hlx"
cp "$repo_root/tests/vectors/iupac-flip-30.hlx" "$corpus/container_parser/flip.hlx"

printf '\x00\x01\x00\x00\x00\x00\x00\x00\x00A' > "$corpus/block_decoder/raw"
printf '\x01\x05\x00\x00\x00\x00\x00\x00\x00\x00\x01\x00\x09\x00\x01\x03>r\n\x02\x01\x01\x01' > "$corpus/block_decoder/fasta"
printf '\x02\x09\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x00\x01\x11\x00I\x01\x03@r\n\x02\x01\x01\x01\x03\x02+\n\x04\x01\x01\x01' > "$corpus/block_decoder/fastq"
printf '\x01\x00\x00\x00\x00\x00\x00\x00\x05\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x05\x00\x00\x00\x00\x00\x00\x00\x01\x00\x00\x00a' > "$corpus/record_index/one"
printf 'compress\x00-o\x00out.hlx\x00in.fa\x00' > "$corpus/cli_args/compress"
printf 'extract\x00--record\x00r1\x00--stdout\x00archive.hlx\x00' > "$corpus/cli_args/extract"
printf '\x00\x00binary\nbytes\xff\x00' > "$corpus/archive_writer/generic"
printf '\x01\x02@r\nACGT\n+\nIIII\n' > "$corpus/archive_writer/generic_override"
printf '\x02\x01>r1 iupac\nacgtnryswkmbdhv\n>r2\nACGT\n' > "$corpus/archive_writer/fasta_iupac"
printf '\x00\x02>detected\nACGT\n' > "$corpus/archive_writer/fasta_detected"
printf '\x03\x02@r1\nACGT\n+\nIIII\n@r2\nTT\n+\n##\n' > "$corpus/archive_writer/fastq_valid"
printf '\x03\x00@broken\nACGT\n+\nII\nnot-a-record\n' > "$corpus/archive_writer/fastq_malformed"
printf '\x03\x01@r1\nA\n+\nI\nnot-a-header\n' > "$corpus/archive_writer/fastq_mixed"

for target in container_parser block_decoder record_index cli_args archive_writer; do
  echo "fuzz: $target ${seconds}s"
  cargo +nightly fuzz run "$target" -- -max_total_time="$seconds"
done

#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
seconds="${FUZZ_SECONDS:-10}"
corpus="$repo_root/fuzz/corpus"

for target in container_parser block_decoder record_index cli_args archive_writer; do
  mkdir -p "$corpus/$target"
  cp "$repo_root/fuzz/seeds/$target"/* "$corpus/$target/"
done

for target in container_parser block_decoder record_index cli_args archive_writer; do
  echo "fuzz: $target ${seconds}s"
  cargo +nightly fuzz run "$target" -- -max_total_time="$seconds"
done

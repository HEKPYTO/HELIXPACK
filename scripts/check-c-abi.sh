#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out_dir="$(mktemp -d)"
trap 'rm -rf "$out_dir"' EXIT

cargo build --release --locked --manifest-path "$repo_root/Cargo.toml" > /dev/null
cc_bin="${CC:-cc}"
case "$(uname -s)" in
  Darwin)
    libs=(-lpthread -lm)
    ;;
  *)
    libs=(-lpthread -ldl -lm)
    ;;
esac
"$cc_bin" -std=c11 -Wall -Wextra -Werror \
  -I "$repo_root/include" \
  "$repo_root/tests/c_smoke.c" \
  "$repo_root/target/release/libhelixpack.a" \
  "${libs[@]}" \
  -o "$out_dir/c_smoke"
"$out_dir/c_smoke" "$repo_root/tests/vectors/iupac.fa.hlx"

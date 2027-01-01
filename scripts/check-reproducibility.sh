#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-$(rustc -vV | awk '/^host: /{print $2}')}"
if [ -z "$target" ]; then
  echo "reproducibility: could not determine target" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

export LC_ALL=C
export TZ=UTC
export SOURCE_DATE_EPOCH=0
export CARGO_INCREMENTAL=0
export COPYFILE_DISABLE=1
unset CFLAGS CXXFLAGS LDFLAGS RUSTDOCFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_TARGET_DIR
rustflags="-C debuginfo=0 --remap-path-prefix=$repo_root=/helixpack"
export RUSTFLAGS="$rustflags"

sbom="${HELIXPACK_SBOM:-}"
if [ -z "$sbom" ]; then
  if [ -f "$repo_root/sbom/helixpack.spdx.json" ]; then
    sbom="$repo_root/sbom/helixpack.spdx.json"
  elif command -v cargo-sbom >/dev/null 2>&1; then
    sbom="$work/helixpack.spdx.json"
    (cd "$repo_root" && cargo sbom --output-format spdx_json_2_3 > "$sbom")
  else
    echo "reproducibility: set HELIXPACK_SBOM or install cargo-sbom" >&2
    exit 1
  fi
fi
if [ ! -f "$sbom" ]; then
  echo "reproducibility: missing SBOM $sbom" >&2
  exit 1
fi
sbom="$(cd "$(dirname "$sbom")" && pwd)/$(basename "$sbom")"
if [ ! -f "$repo_root/THIRD_PARTY_NOTICES" ]; then
  echo "reproducibility: missing $repo_root/THIRD_PARTY_NOTICES" >&2
  exit 1
fi

for pass in 1 2; do
  build_root="$work/build-$pass"
  target_dir="$build_root/target"
  stage="$build_root/stage/helixpack-$target"
  mkdir -p "$stage"
  CARGO_TARGET_DIR="$target_dir" cargo build --release --locked --target "$target" --manifest-path "$repo_root/Cargo.toml"
  cp "$target_dir/$target/release/helixpack" "$stage/"
  cp "$target_dir/$target/release/libhelixpack.a" "$stage/"
  cp "$repo_root/README.md" "$repo_root/LICENSE" "$repo_root/THIRD_PARTY_NOTICES" "$repo_root/include/helixpack.h" "$stage/"
  cp "$repo_root/include/README.md" "$stage/C-ABI.md"
  cp "$repo_root/man/helixpack.1" "$stage/"
  cp "$repo_root/completions/helixpack.bash" "$repo_root/completions/_helixpack" "$repo_root/completions/helixpack.fish" "$stage/"
  cp "$sbom" "$stage/helixpack.spdx.json"
  "$repo_root/scripts/package-release.sh" "$stage" "$build_root/helixpack-$target.tar.gz"
done

if ! cmp "$work/build-1/helixpack-$target.tar.gz" "$work/build-2/helixpack-$target.tar.gz"; then
  echo "reproducibility: packaged archives differ for $target" >&2
  exit 1
fi
echo "reproducibility: identical archives for $target"

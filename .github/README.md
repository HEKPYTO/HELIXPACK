# CI and release workflows

## Continuous integration

[workflows/ci.yml](workflows/ci.yml) runs on pushes to `main` and pull requests:

- `check` runs `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and
  `cargo test --locked`. Clippy warnings are denied.
- `msrv` runs `cargo test --locked` with Rust 1.88.0.
- `deny` runs `cargo deny check`.
- `archive` builds debug and release binaries, runs `./scripts/check-c-abi.sh`,
  `./scripts/fetch-ecoli.sh`, `./scripts/roundtrip-corpus.sh`, `./scripts/check-determinism.sh`, and
  `./scripts/check-bench.sh`.

## Fuzz workflow

[workflows/fuzz.yml](workflows/fuzz.yml) runs on a daily schedule and manual dispatch. It runs
`FUZZ_SECONDS=300 ./scripts/check-fuzz.sh`, which runs each fuzz target for 300 seconds. The workflow
caches the fuzz corpus and uploads fuzz artifacts when a run fails.

## Release workflow

[workflows/release-build.yml](workflows/release-build.yml) runs on `v*` tags and manual dispatch.
On a tag push, the `version` job checks that the tag equals `v` plus the Cargo package version.
The `version`, `sbom`, and `build` jobs pin Rust 1.88.0.

The workflow runs these jobs:

- `deny` runs `cargo deny check`.
- `sbom` uses cargo-sbom 0.10.0 to generate `helixpack.spdx.json` in SPDX 2.3 JSON format.
- `fuzz` runs `FUZZ_SECONDS=60 ./scripts/check-fuzz.sh`, which runs each fuzz target for 60 seconds.
- `build` runs on Linux x86-64 (`x86_64-unknown-linux-gnu`) and macOS arm64 (`aarch64-apple-darwin`).
  Each target runs the test suite, `./scripts/check-c-abi.sh`, and a release build.

Each target archive has a `helixpack-<target>/` directory containing:

- `helixpack`
- `libhelixpack.a`
- `helixpack.h`
- `C-ABI.md`, copied from [include/README.md](../include/README.md)
- `helixpack.1`
- `helixpack.bash`, `_helixpack`, and `helixpack.fish`
- `helixpack.spdx.json`
- `README.md`
- `LICENSE`

The build jobs produce `helixpack-linux-x86_64.tar.gz` and `helixpack-macos-arm64.tar.gz`, plus a
`.sha256` checksum file for each archive.

On tag pushes, the `publish` job uploads the archives, `.sha256` files, and `helixpack.spdx.json` to
the GitHub release. If the release does not exist, the job creates it with generated notes before
uploading. On manual dispatch, the workflow runs the checks, builds both targets, and uploads
workflow artifacts without publishing a release. No step signs or notarizes the binaries.

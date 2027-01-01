# scripts

All scripts are bash with `set -euo pipefail`. Scripts that run `helixpack` use
`target/debug/helixpack`, except `check-bench.sh`, `bench.sh`, and `check-hostile.sh`, which build
and use `target/release/helixpack`. `HELIXPACK_BIN` overrides the binary path where supported.

- `fetch-ecoli.sh`: downloads the pinned NC_000913.3 FASTA into `target/test-data/NC_000913.3.fa`,
  verifies its SHA-256 with `sha256sum` or `shasum -a 256`, skips the download when the verified
  file already exists, downloads to a temporary file before renaming it into place, and retries
  transient IPv4 network failures.
- `fetch-fastq.sh`: downloads the pinned DRR185769_1 FASTQ into
  `target/test-data/DRR185769_1.fastq`, verifies its SHA-256 with `sha256sum` or `shasum -a 256`,
  skips the download when the verified file already exists, downloads and decompresses through
  temporary files before renaming the verified result into place, and retries transient IPv4
  network failures.
- `package-release.sh STAGE_DIR OUTPUT_TAR_GZ`: creates a deterministic tar.gz from the staged
  release directory. It normalizes timestamps to 2000-01-01 UTC, ownership to 0:0, and permissions
  to 0755 for directories and `helixpack` and 0644 for files, writes sorted ustar entries with GNU
  or BSD tar, uses `gzip -n -9`, checks that two archives from the same stage are byte-identical,
  and writes `OUTPUT_TAR_GZ.sha256` with `sha256sum` or `shasum -a 256`.
- `check-reproducibility.sh [TARGET]`: builds the release binary and static library twice in
  separate temporary target directories with normalized environment and flags (`LC_ALL=C`,
  `TZ=UTC`, `SOURCE_DATE_EPOCH=0`, `CARGO_INCREMENTAL=0`, and `RUSTFLAGS` with debug info disabled
  and repository paths remapped). It stages both builds with the same SBOM from
  `sbom/helixpack.spdx.json`, `HELIXPACK_SBOM`, or `cargo sbom` when available and with
  `THIRD_PARTY_NOTICES`, packages both with `package-release.sh`, and fails when the archives
  differ.
- `verify-release.sh ARCHIVE...`: validates checksums against each archive `.sha256` sidecar when
  present and the directory `SHA256SUMS` when present, extracts each archive, and checks the single
  `helixpack-<target>/` top-level directory, required file layout including `THIRD_PARTY_NOTICES`,
  executable binary, and absence of extra members. For the archive matching the host platform it
  also checks `helixpack --version`
  against the Cargo package version, runs `roundtrip-corpus.sh` with the extracted binary, and
  checks corrupt and truncated archives fail `test` and `decompress`, leave no partial output or
  temporary files, and preserve an existing destination file byte for byte.
- `roundtrip-corpus.sh`: compresses, verifies, decompresses, and byte-compares a synthetic FASTA file,
  a synthetic FASTQ file, a 256-byte binary file, and the pinned E. coli and FASTQ files when
  present. It also checks archive determinism, a byte-flip corruption case, a truncation case, and
  that no partial output remains after a failed decompress.
- `check-determinism.sh`: builds a FASTA input larger than the 8 MiB block target, compresses it with
  `--threads` set to 1, 4, and 8, compares the archive bytes, then verifies and roundtrips the
  result.
- `bench.sh`: builds the release binary. It clones the GenZ reference from
  `https://github.com/ALSER-Lab/GenZ.git` at commit `6247e3913b5ef039438caa7bf05ebfb1e073ac26` and
  builds it. It times minimum-of-five compress and decompress runs for helixpack, gzip -9, zstd -19,
  and GenZ checksum on the pinned E. coli FASTA and DRR185769_1 FASTQ. Single-thread helixpack
  compression uses `-t 1` and multi-thread compression uses `BENCH_HELIX_MULTI_THREADS` (default 4);
  decompression is single-threaded. GenZ uses `BENCH_GENZ_THREADS` (default 4), with `BENCH_THREADS`
  accepted as a fallback when `BENCH_GENZ_THREADS` is unset. It verifies every output byte for byte,
  requires single-thread and multi-thread helixpack archives to be byte-identical, writes
  `benches/baseline.json` with thread counts, per-dataset `helixpack` and `helixpack_multi` results,
  commands, tool versions, and the GenZ repository and commit, and prints comparison and thread
  scaling tables. CPU and RAM detection read `/proc/cpuinfo` and `/proc/meminfo` on Linux and
  `sysctl` on macOS. Timing uses Bash `EPOCHREALTIME`, then Perl `Time::HiRes`, then `date`; SHA-256
  uses `sha256sum` or `shasum -a 256`.
- `check-bench.sh`: validates the top-level `helixpack_multi_threads` field, the per-dataset
  `helixpack_multi` result fields, and the `helixpack_compress_multi` command, failing clearly when
  missing. It runs the release binary with `-t 1` and with the baseline multi-thread count on both
  datasets, requires byte-identical single-thread and multi-thread archives and roundtrip
  decompression, and fails when either helixpack archive size regresses by more than 5 percent
  against the baseline; for E. coli it also fails when the archive is larger than GenZ or zstd size.
  It prints measured compress and decompress times for both thread settings against the committed
  baseline. Set `BENCH_STRICT_TIME=1` to fail when single-thread or multi-thread helixpack compress
  or decompress time regresses by more than 5 percent on the matching baseline CPU. It uses the same
  portable CPU, timing, and SHA-256 detection as `bench.sh`, and CI runs it only on the Linux x86-64
  runner.
- `check-fuzz.sh`: copies the versioned seeds under `fuzz/seeds` into local fuzz corpora and runs
  the container parser, block decoder, record index, CLI argument, and archive writer fuzz targets
  for `FUZZ_SECONDS` per target (default 10).
- `check-c-abi.sh`: builds the release static library, compiles the C smoke test against
  `include/helixpack.h`, and runs open, list, extract, and close against the golden FASTA archive.
- `generate-notices.sh [OUTPUT]`: uses `cargo metadata --locked --filter-platform` unioned across
  `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`, excluding `helixpack`, to write
  deterministic third-party notices to `OUTPUT` (default `THIRD_PARTY_NOTICES`). Each package entry
  lists name, version, license expression, repository, and sorted unique license files from its
  crate root concatenated in order. It fails on metadata failure, missing unpacked registry sources,
  or a package with neither license files nor a license expression.
- `check-notices.sh`: requires `cargo`, `jq`, and unpacked locked registry sources; regenerates
  `THIRD_PARTY_NOTICES` to a temporary file and fails when the tracked file is missing or stale,
  showing a diff when stale.
- `check-docs.sh`: checks relative Markdown links in tracked `README.md` files and fails on broken
  targets. External URLs and absolute URLs are skipped; no repository policy checks are performed.
- `check-hostile.sh`: requires Linux, builds the release binary, and runs low-memory hostile checks
  with a 60 MB address-space limit. It checks that a sparse oversized-metadata archive and a
  100 MiB sparse FASTA line fail with exit 1 and typed resource-limit errors rather than panicking or
  aborting, leave no partial output or temporary files, preserve an existing destination, and that a
  small archive still roundtrips.

## Supported platforms

| Platform | Target triple | Runner | Release archive |
|---|---|---|---|
| Linux x86-64 glibc | `x86_64-unknown-linux-gnu` | `ubuntu-latest` | `helixpack-linux-x86_64.tar.gz` |
| Linux arm64 glibc | `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | `helixpack-linux-aarch64.tar.gz` |

## Continuous integration

[ci.yml](../.github/workflows/ci.yml) runs on pushes to `main` and pull requests:

- `check` runs `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and
  `cargo test --locked`. Clippy warnings are denied.
- `msrv` runs `cargo test --locked` with Rust 1.88.0.
- `deny` runs `cargo deny check`.
- `test` runs a native matrix across both supported Linux targets on their runners. Each entry checks
  that the runner host triple matches the matrix target, then runs `cargo test --locked`,
  `cargo build --locked`, `./scripts/check-c-abi.sh`, `./scripts/fetch-ecoli.sh`,
  `./scripts/fetch-fastq.sh`, `./scripts/roundtrip-corpus.sh`, and
  `./scripts/check-determinism.sh`, followed by a release-binary smoke test for `--version`,
  compress, test, and decompress with byte comparison. The Linux x86-64 entry also runs
  `./scripts/check-docs.sh`, `./scripts/check-notices.sh`, `./scripts/check-hostile.sh`, and
  `./scripts/check-bench.sh`.

[fuzz.yml](../.github/workflows/fuzz.yml) runs on a daily schedule and manual dispatch. It runs
`FUZZ_SECONDS=300 ./scripts/check-fuzz.sh`, which runs each fuzz target for 300 seconds. The workflow
caches `fuzz/corpus` and uploads corpus and crash artifacts on every run.

Public CI and release workflows do not run formal helper models or perform an external security
audit, and do not directly compare archive files across the two Linux targets; both targets run the
same pinned archive-byte tests.

## Release workflow

[release-build.yml](../.github/workflows/release-build.yml) runs on `v*` tags and manual dispatch.
On a tag push, the `version` job checks that the tag equals `v` plus the Cargo package version. The
version, check, SBOM, reproducibility, and build jobs use Rust 1.88.0; the fuzz job uses nightly.

The workflow runs these jobs:

- `check` pins Rust 1.88.0 with rustfmt and Clippy, runs `cargo fmt --check`,
  `cargo clippy --all-targets --locked -- -D warnings`, `./scripts/check-docs.sh`, and
  `./scripts/check-notices.sh`, and uploads `THIRD_PARTY_NOTICES` as the `notices` artifact.
- `deny` runs `cargo deny check`.
- `sbom` uses cargo-sbom 0.10.0 to generate `helixpack.spdx.json` in SPDX 2.3 JSON format.
- `fuzz` runs `FUZZ_SECONDS=300 ./scripts/check-fuzz.sh`, which runs each fuzz target for 300 seconds.
- `reproducibility` runs across both supported Linux targets on their native runners after `check`.
  It downloads the SBOM artifact and runs `./scripts/check-reproducibility.sh` for the runner
  target, which builds twice in separate target directories with normalized environment and flags,
  stages `THIRD_PARTY_NOTICES`, packages both with `./scripts/package-release.sh`, and compares the
  archive bytes.
- `build` runs across both supported Linux targets on their native runners. Each target checks that
  the runner host triple matches the matrix target, then runs `cargo test --locked`,
  `cargo build --locked`, and `./scripts/check-c-abi.sh` under normal flags, fetches both pinned
  datasets, and runs `./scripts/roundtrip-corpus.sh` and `./scripts/check-determinism.sh`. The
  Linux x86-64 target also runs `./scripts/check-hostile.sh` and `./scripts/check-bench.sh`. The
  release build then uses the same normalized environment and flags as
  `./scripts/check-reproducibility.sh` (`TZ=UTC`, `LC_ALL=C`, `SOURCE_DATE_EPOCH=0`,
  `CARGO_INCREMENTAL=0`, `COPYFILE_DISABLE=1`, and `RUSTFLAGS` with debug info disabled and
  repository paths remapped), stages the release including `THIRD_PARTY_NOTICES`, packages it with
  `./scripts/package-release.sh`, and verifies it with `./scripts/verify-release.sh`.
- `attest` downloads the build artifacts, SBOM, and notices, combines the per-archive checksum files
  into a sorted `SHA256SUMS`, verifies local checksums, and creates signed provenance attestations
  with `actions/attest@v4` for both archives, both `.sha256` files, `SHA256SUMS`,
  `helixpack.spdx.json`, and `THIRD_PARTY_NOTICES` using `contents: read`, `id-token: write`, and
  `attestations: write` permissions. It uploads those seven files as the `release-assets` artifact.

Each target archive is named `helixpack-<platform>.tar.gz` and contains a
`helixpack-<target>/` directory with:

- `helixpack`
- `libhelixpack.a`
- `helixpack.h`
- `C-ABI.md`, copied from [include/README.md](../include/README.md)
- `helixpack.1`
- `helixpack.bash`, `_helixpack`, and `helixpack.fish`
- `helixpack.spdx.json`
- `README.md`
- `LICENSE`
- `THIRD_PARTY_NOTICES`

Packaging normalizes archive entry timestamps, ownership, and permissions, sorts entries, uses
ustar headers, and removes gzip header timestamps and names with `gzip -n -9`. The packaging script
also packages the same stage twice and fails if the two archives differ. Each target produces its
archive and a per-archive `.sha256` file. `verify-release.sh` checks archive checksums, layout, and
the embedded binary version, and runs recovery checks for corrupt and truncated archives that leave
no partial output and preserve an existing destination file.

On tag pushes, the `publish` job downloads the `release-assets` artifact, verifies local checksums
and archives, creates the release only if it is absent with
`--title "HelixPack $GITHUB_REF_NAME" --generate-notes`, and uploads both archives, their
`.sha256` files, `SHA256SUMS`, `helixpack.spdx.json`, and `THIRD_PARTY_NOTICES`. It then checks the
release asset list, downloads the release assets, verifies
the downloaded combined and per-archive checksums, runs `./scripts/verify-release.sh`, and verifies
an attestation for every published asset with `gh attestation verify`. The release body is supplied
by the approved release process when the release is created beforehand. On manual dispatch, the
workflow runs the checks, builds all targets, and uploads workflow artifacts without publishing a
release. No step signs or notarizes the binaries; checksums and attestations cover integrity and
provenance.

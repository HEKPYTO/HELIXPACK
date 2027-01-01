# HelixPack

![license](https://img.shields.io/badge/license-Apache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.88%2B-orange)
![version](https://img.shields.io/badge/version-0.2.0-green)

HelixPack is a lossless, seekable archive for FASTA and FASTQ files. It preserves every input byte,
including headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, and quality
scores.

The compression design follows:

> A. Ravishankar Venkatdas et al., *GenZ: Universal Compression of FASTA,
> FASTQ, and FASTR representations*, arXiv:2612.37945.
> https://arxiv.org/abs/2612.37945

Independent work. Not affiliated with or endorsed by the GenZ authors. Clean-room implementation
written from the published paper and byte-level observations of archives; it copies no GenZ source
code.

## Release status and limits

HelixPack 0.2.0 is the current release for the supported platforms and features documented here. It
does not claim support beyond them.

- Supported prebuilt platforms are Linux x86-64 glibc and Linux arm64 glibc. Other targets, including
  macOS and Windows, are unsupported and not release-gated, and no release artifacts are provided
  for them. Rust 1.88 or newer is required; release builds pin Rust 1.88.0.
- `-t` and `--threads` apply to compression only and accept 1 to 256 threads (default 1). Archive
  output is byte-identical for every accepted thread count, verified by tests and determinism
  scripts. Decompression, verification, and extraction are sequential. Blocks target 8 MiB, so
  E. coli K-12 MG1655 fits in one block and extra threads do not speed up its compression. Pending
  raw blocks flush at the thread count or 64 MiB, whichever comes first.
- Resource and error limits: archive metadata (block table plus record index) is capped at 64 MiB;
  compression caps FASTA/FASTQ input lines at 8 MiB and FASTQ records at 64 MiB. Malformed metadata,
  oversized lines or records, and allocation failures return nonzero typed errors instead of
  aborting. Failed path writes remove temporary files and leave any existing destination unchanged.
  Extraction can still require memory proportional to the selected record size.
- FASTA and FASTQ codecs retain known archive-size and performance losses against gzip, zstd, and
  GenZ on the committed FASTQ dataset. See [benches/README.md](benches/README.md) for benchmark
  tables and methods.
- No FASTR or `.genz` support. No encryption, code signing, notarization, incremental append, or
  repair command. Archives are verified, and failed path writes preserve an existing destination with
  no partial output. Recovery means re-extracting or restoring from the original input or a verified
  copy.
- Formal modeling covers only pure helper properties: varint, header, footer, and block-entry
  encoding and parsing; bounded record-index parsing; canonical base mapping, bounded 2-bit packing,
  line classification, bounded exception routing, raw-block decoding, codec classification, and
  stream-budget/chunk accounting; archive layout and record-overlap arithmetic; thread-count
  validation; pure CLI selection and exit-code mapping; and pure C ABI status, argument, buffer-plan,
  and callback-status helpers. Archive file I/O, metadata validation, full FASTA/FASTQ codecs and
  decompression, CRC32C and BLAKE3 guarantees, CLI process wiring and atomic file operations, and C
  ABI pointer, handle-lifetime, memory, reentrancy, and callback behavior are not formally modeled
  and rely on tests, fuzzing, and caller contracts. Public workflows do not run formal models. No
  external security audit is claimed.
- Supply chain: release archives include an SPDX SBOM, README, LICENSE, and `THIRD_PARTY_NOTICES`;
  the release publishes per-archive `.sha256` files, a sorted `SHA256SUMS`, the SBOM,
  `THIRD_PARTY_NOTICES`, and GitHub provenance attestations for every asset. Packaging is normalized
  and repeated builds are compared per target.

## Features

- Archives FASTA, FASTQ, and arbitrary byte streams in a versioned v1 container.
- Preserves headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, separator lines,
  and quality scores byte for byte.
- Uses a lossless 2-bit sequence codec for FASTA and FASTQ blocks.
- Verifies archives with mandatory CRC32C block checksums, a metadata CRC32C, and a BLAKE3 stream
  digest.
- Lists and extracts records by raw name bytes or zero-based ordinal. Extraction reads only blocks
  that overlap the selected record.
- Provides a Rust library, CLI, `info --json`, and C ABI static library. No Python or JavaScript
  runtime is required.
- Writes compressed archives to stdout when `-o` is omitted.
- Compresses blocks concurrently with `-t` and `--threads` from 1 to 256 threads; output is
  byte-identical across thread counts.
- Writer and codec logic is deterministic: thread-count tests verify identical output, and
  cross-platform tests pin BLAKE3 hashes for multi-block generic, FASTA, and FASTQ archives on both
  supported Linux targets. Public CI does not directly compare archive files across machines.

## Quick start

Build requires Rust 1.88 or newer with Cargo. `cargo install` places `helixpack` in `~/.cargo/bin`.
Keep that directory on `PATH`. Run these commands from the repository root.

```sh
cargo install --path . --locked
printf '>seq1\nACGTRYNacgt\n' > genome.fa
helixpack compress -o genome.hlx genome.fa
helixpack test genome.hlx
helixpack info --json genome.hlx
helixpack list genome.hlx
helixpack extract --record seq1 -o seq1.fa genome.hlx
cmp seq1.fa genome.fa
helixpack decompress -o genome.fa.out genome.hlx
cmp genome.fa genome.fa.out
```

Prebuilt archives are on the
[v0.2.0 release](https://github.com/HEKPYTO/HELIXPACK/releases/tag/v0.2.0):
`helixpack-linux-x86_64.tar.gz` and `helixpack-linux-aarch64.tar.gz`. Each archive has a `.sha256`
checksum file; the release also publishes `SHA256SUMS`, `helixpack.spdx.json`, and
`THIRD_PARTY_NOTICES`. Verify a download with `sha256sum -c <archive>.sha256` or
`shasum -a 256 -c <archive>.sha256`.

## CLI contract

Commands are `compress`, `decompress`, `test`, `list`, `info`, and `extract`; see
[src/cli/README.md](src/cli/README.md) for options and atomic output rules. Exit codes are `0`
success, `1` corruption or I/O error, and `2` usage error.

On Unix/Linux, `extract --record NAME` accepts raw name bytes, including non-UTF-8 names. On
non-Unix platforms, `--record` requires valid UTF-8. Duplicate names select the first matching record
in index order; use `--ordinal` to select another occurrence. `list` emits each record as four
TAB-separated fields followed by LF: ordinal, raw name bytes, source offset, and source length. Name
bytes are not escaped, so a name containing TAB or LF bytes is emitted raw and can make line parsing
ambiguous.

## Results

The committed baseline in [benches/README.md](benches/README.md) compares HelixPack with `gzip -9`,
`zstd -19`, and GenZ checksum. Lower is better for archive bytes and times; higher is better for
ratio. Bold marks the best value per metric for each dataset.

| Dataset | Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---|---:|---:|---:|---:|
| E. coli K-12 MG1655 (4,708,035 bytes) | helixpack | **1,160,678** | **4.0563** | 104 | 208 |
| | gzip -9 | 1,387,088 | 3.3942 | 7,201 | 16 |
| | zstd -19 | 1,315,192 | 3.5797 | 4,177 | 7 |
| | GenZ checksum | 1,160,727 | 4.0561 | **8** | **4** |
| FASTQ DRR185769_1 (22,841,338 bytes) | helixpack | 12,476,207 | 1.8308 | 366 | 813 |
| | gzip -9 | 6,606,733 | 3.4573 | 7,309 | 96 |
| | zstd -19 | **4,422,772** | **5.1645** | 21,726 | **27** |
| | GenZ checksum | 7,276,402 | 3.1391 | **37** | 35 |

HelixPack has the smallest archive and highest ratio on E. coli K-12 MG1655. On FASTQ, HelixPack
produces a larger archive than all three reference tools, compresses slower than GenZ checksum, and
decompresses slower than all three. FASTQ has 3 blocks, so 4 threads reduce compression from 366 ms
to 154 ms (2.38x); E. coli fits one block and does not scale. Archives are byte-identical across
thread counts. Host details, tool versions, input hashes, thread scaling, and methods are in
[benches/README.md](benches/README.md).

## Development

Run these commands from the repository root.

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo deny check
./scripts/fetch-ecoli.sh
./scripts/fetch-fastq.sh
./scripts/roundtrip-corpus.sh
./scripts/check-determinism.sh
./scripts/check-bench.sh
./scripts/bench.sh
./scripts/check-fuzz.sh
./scripts/check-c-abi.sh
./scripts/check-hostile.sh
./scripts/check-docs.sh
./scripts/check-notices.sh
./scripts/check-reproducibility.sh
```

`generate-notices.sh` regenerates `THIRD_PARTY_NOTICES` from the locked dependency graph for both
Linux targets; `check-notices.sh` verifies the tracked file matches. `check-docs.sh` checks relative
links in tracked README files. `check-hostile.sh` checks low-memory rejection of hostile metadata and
oversized inputs. `check-reproducibility.sh` builds and packages the release twice in separate
target directories for one target and compares the archive bytes. It needs `cargo-sbom` or an SPDX
SBOM supplied through `HELIXPACK_SBOM`. Release packaging uses
`./scripts/package-release.sh STAGE_DIR OUTPUT_TAR_GZ` and `./scripts/verify-release.sh ARCHIVE...`
to check archive layout, checksums, embedded version, and recovery behavior.

## CI and release

CI runs `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and
`cargo test --locked` on stable, plus `cargo test --locked` on Rust 1.88.0. Dependency policy checks
cover advisories, bans, licenses, and sources. A native two-platform Linux matrix covers Linux
x86-64 and Linux arm64. Each entry checks the runner host triple, runs tests, builds debug and
release binaries, checks C ABI smoke tests, fetches pinned datasets, runs corpus roundtrips and
thread determinism checks, and runs a release-binary smoke test. The Linux x86-64 entry also runs
`./scripts/check-docs.sh`, `./scripts/check-notices.sh`, `./scripts/check-hostile.sh`, and
`./scripts/check-bench.sh`. The fuzz workflow runs all five targets for 300 seconds each daily or on
manual dispatch.

Public workflows do not run formal helper models or perform an external security audit, and do not
directly compare archive files across the two Linux targets; both targets run the same pinned
archive-byte tests.

Release tags `v*` must match the Cargo package version. The version, check, SBOM, reproducibility,
and build jobs pin Rust 1.88.0; the fuzz job uses nightly. The check job runs `cargo fmt --check`,
`cargo clippy --all-targets --locked -- -D warnings`, `./scripts/check-docs.sh`, and
`./scripts/check-notices.sh`. The workflow runs dependency checks, generates an SPDX 2.3 JSON SBOM,
runs 300 seconds of fuzzing per target, and checks reproducible packaging per target. It builds
archives for Linux x86-64 and Linux arm64; the Linux x86-64 build job also runs
`./scripts/check-hostile.sh` and `./scripts/check-bench.sh`. Each archive includes the binary, static
C ABI library, header, `C-ABI.md`, man page, completions, SBOM, README, LICENSE, and
`THIRD_PARTY_NOTICES`. The workflow publishes two archives, two `.sha256` sidecars, a sorted
`SHA256SUMS` file, `helixpack.spdx.json`,
`THIRD_PARTY_NOTICES`, and provenance attestations for all seven assets, then verifies the downloaded
release assets. Packaging normalizes timestamps, ownership, and permissions and compares two builds
per target for byte-identical archives. No release step performs code signing or notarization.

## Documentation

| Document | Contents |
|---|---|
| [benches/README.md](benches/README.md) | Benchmark tables, methods, thread scaling, and baseline checks |
| [src/README.md](src/README.md) | Source layout, dependencies, and module map |
| [src/archive/README.md](src/archive/README.md) | Archive scope, integrity, resource limits, recovery, and versioning |
| [src/codec/README.md](src/codec/README.md) | Raw, FASTA, and FASTQ block codecs, streaming, and verification scope |
| [src/cli/README.md](src/cli/README.md) | CLI commands, atomic output, recovery, limits, and exit codes |
| [src/error/README.md](src/error/README.md) | Typed errors and exit code mapping |
| [src/format/README.md](src/format/README.md) | Normative format v1 contract: wire grammar, checksums, codecs, validation, determinism, and limits |
| [include/README.md](include/README.md) | C ABI functions, status codes, buffer rules, platforms, and limits |
| [tests/README.md](tests/README.md) | Test layout, coverage, golden vectors, and fuzzing |
| [scripts/README.md](scripts/README.md) | Corpus, determinism, benchmark, fuzz, notices, documentation, release, and C ABI scripts |
| [man/README.md](man/README.md) | Manual page source, limits, and installation |
| [completions/README.md](completions/README.md) | Bash, Zsh, and Fish completions |
| [fuzz/README.md](fuzz/README.md) | Five fuzz targets and local runner |
| [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) | Third-party dependency license notices |

## Support, security, and compatibility

Report bugs in the [repository issue tracker](https://github.com/HEKPYTO/HELIXPACK/issues). Include
the HelixPack version from `helixpack --version`, operating system and architecture, and a minimal
input or archive that reproduces the problem. Supported platforms are Linux x86-64 glibc and Linux
arm64 glibc; other targets are unsupported and not release-gated.

Security fixes are provided for the current 0.2.x release line while it is current. No long-term
support or older-release backport promise is made. Format version 1.0 is frozen and read/write
compatible across 0.2.x; any incompatible wire-format change requires a new major format version.
Deprecations, including deprecation of v1 read or write support, are announced in release notes or
the changelog before removal. Upgrades replace the binary; HelixPack stores no configuration or
state directory.

Report security issues privately through
[GitHub private vulnerability reporting](https://github.com/HEKPYTO/HELIXPACK/security/advisories/new).
Do not include vulnerability details in a public issue. Checksums detect accidental corruption and do
not authenticate archives against tampering. Checksums and provenance attestations do not replace
cryptographic signatures. Release binaries are not code-signed or notarized, and no external security
audit is claimed. The binaries and libraries make no network calls and collect no telemetry.

## License

Apache License 2.0. See [LICENSE](LICENSE). Third-party dependency licenses are listed in
[THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES).

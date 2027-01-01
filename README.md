# HelixPack

![license](https://img.shields.io/badge/license-Apache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.88%2B-orange)
![version](https://img.shields.io/badge/version-0.1.1-green)

HelixPack is a lossless, seekable archive for FASTA and FASTQ files. It preserves every input byte,
including headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, and quality
scores. The design follows A. Ravishankar Venkatdas et al., *GenZ: Universal Compression of FASTA,
FASTQ, and FASTR representations* ([arXiv:2612.37945](https://arxiv.org/abs/2612.37945)). HelixPack
is independent work, not affiliated with or endorsed by the GenZ authors. It is a clean-room
implementation written from the published paper and byte-level observations of archives, and it
copies no GenZ source code.

## Features

- Archives FASTA, FASTQ, and arbitrary byte streams in a versioned v1 container.
- Preserves headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, separator lines,
  and quality scores byte for byte.
- Uses a lossless 2-bit sequence codec for FASTA and FASTQ blocks.
- Verifies archives with mandatory CRC32C block checksums, a metadata CRC32C, and a BLAKE3 stream
  digest.
- Lists and extracts records by name or zero-based ordinal. Extraction reads only blocks that overlap
  the selected record.
- Provides a Rust library, CLI, `info --json`, and C ABI static library. No Python or JavaScript
  runtime is required.
- Writes archives to stdout when `-o` is omitted.
- Compresses on one thread in this release. `-t` and `--threads` accept values of 1 or more.
- Does not support FASTR or `.genz` archives.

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

Prebuilt archives for Linux x86-64 and macOS arm64 are available from the
[v0.1.1 release](https://github.com/HEKPYTO/HELIXPACK/releases/tag/v0.1.1). Each archive has a
`.sha256` checksum file.

## Results

Lower is better for archive bytes. Higher is better for ratio. Bold marks the best value for each
dataset.

| Dataset | Tool | Archive bytes | Ratio |
|---|---|---:|---:|
| E. coli K-12 MG1655 | helixpack | **1,160,678** | **4.0563** |
| | gzip -9 | 1,387,088 | 3.3942 |
| | zstd -19 | 1,315,192 | 3.5797 |
| | GenZ checksum | 1,160,727 | 4.0561 |
| DRR185769_1 | helixpack | 12,476,207 | 1.8308 |
| | gzip -9 | 6,606,733 | 3.4573 |
| | zstd -19 | **4,422,772** | **5.1645** |
| | GenZ checksum | 7,276,402 | 3.1391 |

HelixPack has the smallest archive and highest ratio on E. coli K-12 MG1655. On DRR185769_1, its
archive is larger and its ratio is lower than those of `gzip -9`, `zstd -19`, and GenZ checksum. Full
compress and decompress times, host details, and methods are in [benches/README.md](benches/README.md).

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
```

## CI and release

CI runs formatting, Clippy with warnings denied, tests on stable and Rust 1.88.0, dependency checks,
C ABI tests, corpus roundtrip, determinism, and benchmark baseline checks. The fuzz workflow runs
each fuzz target for 300 seconds daily or on manual dispatch.

Release tags `v*` must match the Cargo package version. The release workflow runs dependency checks,
generates an SPDX SBOM, runs 60 seconds of fuzzing per target, tests and builds Linux x86-64 and
macOS arm64 archives, and uploads archives, checksums, and the SBOM to the GitHub release. Archives
include the binary, static C ABI library, header, `C-ABI.md`, man page, completions, SBOM, README,
and LICENSE. No step signs or notarizes binaries.

## Documentation

| Document | Contents |
|---|---|
| [benches/README.md](benches/README.md) | Benchmark tables, methods, and baseline checks |
| [src/README.md](src/README.md) | Source layout, dependencies, and module map |
| [src/archive/README.md](src/archive/README.md) | Archive scope, integrity, limits, and versioning |
| [src/codec/README.md](src/codec/README.md) | Raw, FASTA, and FASTQ block codecs |
| [src/cli/README.md](src/cli/README.md) | CLI commands, atomic output, and exit codes |
| [src/error/README.md](src/error/README.md) | Typed errors and exit code mapping |
| [src/format/README.md](src/format/README.md) | Archive format v1 layout and metadata checksum coverage |
| [include/README.md](include/README.md) | C ABI functions, status codes, and buffer rules |
| [tests/README.md](tests/README.md) | Test layout and golden vectors |
| [scripts/README.md](scripts/README.md) | Corpus, determinism, benchmark, fuzz, and C ABI scripts |
| [man/README.md](man/README.md) | Manual page source and installation |
| [completions/README.md](completions/README.md) | Bash, Zsh, and Fish completions |
| [fuzz/README.md](fuzz/README.md) | Fuzz targets and local runner |

## Support and security

Report bugs in the [repository issue tracker](https://github.com/HEKPYTO/HELIXPACK/issues). Include
the HelixPack version from `helixpack --version`, operating system, and a minimal input or archive
that reproduces the problem.

Report security issues privately through
[GitHub private vulnerability reporting](https://github.com/HEKPYTO/HELIXPACK/security/advisories/new).
Do not include vulnerability details in a public issue.

## License

Apache License 2.0. See [LICENSE](LICENSE).

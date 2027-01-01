# HelixPack

![license](https://img.shields.io/badge/license-Apache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.88%2B-orange)
![version](https://img.shields.io/badge/version-0.1.0-green)

HelixPack is a lossless, seekable archive for FASTA and FASTQ files. It preserves every input byte,
including headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, and quality
scores. Every block carries a CRC32C checksum. The footer carries a BLAKE3 digest of the original
stream. A record index supports random access by record name or ordinal.

Paper:

> Anushka Ravishankar Venkatdas, Adrian Tkachenko, Allison Kim, Aman Syed, Farah
> Silk, Jood Jumah, Isaiah Bryant, Mohammed Alser, *GenZ: Universal Compression
> of FASTA, FASTQ, and FASTR representations*, arXiv:2612.37945, 22 December
> 2026. https://arxiv.org/abs/2612.37945

Independent work. Not affiliated with or endorsed by the GenZ authors.

HelixPack is a clean-room implementation written from the published paper and byte-level
observations of archives. No GenZ source code was copied.

## What it does

- Archives FASTA, FASTQ, and arbitrary byte streams in a versioned container. FASTA and FASTQ
  blocks use a 2-bit sequence codec with lossless exception and formatting streams when the result
  is smaller than the raw block.
- Preserves headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, separator
  lines, and quality scores byte for byte.
- Stores a mandatory CRC32C per block, a metadata CRC32C, a BLAKE3 digest of the original stream,
  and a record index.
- Provides `list` and `extract` by record name or zero-based ordinal. Extraction reads only blocks
  that overlap the selected record.
- Writes archives to stdout when `-o` is omitted.
- Provides a Rust library, CLI, `info --json`, and a C ABI static library. No Python or JavaScript
  runtime is required.

## Scope and compatibility

| Area | Status | Notes |
|---|---|---|
| 2-bit ACGT packing | Implemented | FASTA and FASTQ sequence streams pack DNA bases in 2 bits. RNA alphabet selection is also implemented. |
| IUPAC, lowercase, and formatting exceptions | Implemented | Exception and formatting streams keep IUPAC codes, lowercase bases, gaps, line wraps, and line endings byte-exact. |
| Deterministic output | Implemented | The same input and options produce identical archive bytes. |
| Threaded compression | Not implemented | `-t` and `--threads` accept values of 1 or more, but this release compresses on one thread. |
| FASTA and FASTQ archive | Implemented | v1 container with a record index, block checksums, listing, and extraction. |
| FASTR representation | Not implemented | HelixPack accepts FASTA, FASTQ, and arbitrary bytes only. |
| GenZ ACGTN rewrite mode | Not implemented | HelixPack does not rewrite sequences to ACGTN for generic compressors. |
| `.genz` archive compatibility | Incompatible | HelixPack reads and writes only HelixPack v1 archives. |
| FASTQ quality encoding | Implemented, with losses | Raw and byte-RLE quality streams exist. On DRR185769_1, HelixPack archives are larger than zstd and GenZ. |
| Per-block CRC32C | Always on | Mandatory on every block, plus a metadata CRC32C over the header, block table, record index, and footer fields. |
| BLAKE3 stream digest | Implemented | The footer stores a BLAKE3 digest of the original byte stream. |
| Record index and block seeking | Implemented | `list` and `extract` use record metadata. Extraction reads only overlapping blocks. |
| JSON info and C ABI | Implemented | `info --json` emits one JSON line. `helixpack.h` exposes open, list, extract, and close. |

## Quick start

Prerequisites: Rust 1.88 or newer with Cargo. `cargo install` places `helixpack` in `~/.cargo/bin`.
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

Prebuilt release archives for Linux x86-64 and macOS arm64 are listed under [Release](#release).

## Benchmarks

Both tables compare helixpack with `gzip -9`, `zstd -19`, and GenZ with checksums. Bold marks the
best result per metric, and losses are kept in the tables.

### E. coli K-12 MG1655

Lower is better for archive bytes and times. Higher is better for ratio.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---|---|---|---|
| helixpack | **1,160,678** | **4.0563** | 107 | 187 |
| gzip -9 | 1,387,088 | 3.3942 | 7,197 | 19 |
| zstd -19 | 1,315,192 | 3.5797 | 3,846 | 7 |
| GenZ checksum | 1,160,727 | 4.0561 | **7** | **4** |

### FASTQ DRR185769_1

Lower is better for archive bytes and times. Higher is better for ratio.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---|---|---|---|
| helixpack | 12,476,207 | 1.8308 | 382 | 598 |
| gzip -9 | 6,606,733 | 3.4573 | 13,003 | 117 |
| zstd -19 | **4,422,772** | **5.1645** | 19,541 | **32** |
| GenZ checksum | 7,276,402 | 3.1391 | **32** | 41 |

The whole-stream quality candidate comparison on this FASTQ is 10,878,136 bytes for raw quality and
6,886,639 bytes for a byte-RLE quality estimate. The codec resets runs at 8 MiB block boundaries.
HelixPack selects byte-RLE and still loses to GenZ and zstd because quality encoding and record index
overhead are larger.

Reference GenZ results use [ALSER-Lab/GenZ](https://github.com/ALSER-Lab/GenZ) at commit
`6247e3913b5ef039438caa7bf05ebfb1e073ac26` with `--checksum`. Those GenZ runs used four threads. The
helixpack, gzip -9, and zstd -19 runs used one thread. This release does not implement multithreaded
HelixPack compression. Inputs: NC_000913.3, 4,708,035 bytes, SHA-256
`6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7`. DRR185769_1, 22,841,338
bytes, SHA-256 `b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68`. Host: 13th
Gen Intel(R) Core(TM) i9-13900K, 33,386,418,176 bytes RAM. Values are the minimum of 5 runs. Exact
commands and machine-readable values are in [benches/baseline.json](benches/baseline.json).
Regenerate them with `./scripts/bench.sh`.

## Trust model

- Roundtrip is byte-exact for FASTA, FASTQ, and arbitrary bytes. Every header, IUPAC code,
  lowercase base, gap, line wrap, line ending, separator line, and quality score is restored
  unchanged.
- Integrity is mandatory. Each block stores a CRC32C over its stored bytes. Metadata carries a
  CRC32C over the header, block table, record index, and footer fields. The footer stores a BLAKE3
  digest of the original stream. `test` and `decompress` verify every block, the stream digest, and
  the record index.
- Metadata damage and truncation are rejected on open. Data corruption in block payloads is
  rejected when those bytes are read. `extract` checks the CRC32C of each block overlapping the
  selected record. `list` and `info` read metadata only, so run `test` to verify the whole archive.
- Exit code 1 reports runtime or data errors, including corruption, I/O errors, and missing records.
  Exit code 2 is a usage error. File outputs use a temporary file in the destination directory and
  an atomic rename, so a failed file output leaves no partial file. `decompress --stdout` writes
  only after verification, and `extract --stdout` writes only after the full record is read.
- Archive bytes are deterministic. The same input and options produce identical archive bytes.
- Checksums are unkeyed. They detect accidental corruption, not tampering by someone who can
  rewrite the archive and recompute them. Archives are not encrypted, so anyone with the file can
  read its contents. Sign or hash the archive file with a separate trusted mechanism when you need
  authenticity.
- The `helixpack` CLI makes no network calls and collects no telemetry.
- Only archive format v1.0 is accepted. Other format versions, unknown codec ids, and unknown
  content kinds are rejected.

## Resource limits

- The block target is 8 MiB. FASTA blocks split between lines, FASTQ blocks split between records,
  and generic input uses 8 MiB chunks. An oversized FASTA line or FASTQ record stays in a single
  larger block.
- File lengths, block counts, block offsets, block lengths, record offsets, and record lengths are
  64-bit values. Record name length is a 32-bit value.
- There is no configured input size cap. Valid inputs are bounded by the format fields, available
  disk and memory, and platform limits.
- Opening an archive loads the block table and record index into memory. Verification processes one
  block at a time. Extraction loads the selected record into memory.

## Release

Current release: [v0.1.0 release](https://github.com/HEKPYTO/HELIXPACK/releases/tag/v0.1.0).
Download archives and checksum files from that release. The release workflow runs on `v*` tags and
manual dispatch.

| Target | Archive | Checksum file |
|---|---|---|
| Linux x86-64 (`x86_64-unknown-linux-gnu`) | `helixpack-linux-x86_64.tar.gz` | `helixpack-linux-x86_64.tar.gz.sha256` |
| macOS arm64 (`aarch64-apple-darwin`) | `helixpack-macos-arm64.tar.gz` | `helixpack-macos-arm64.tar.gz.sha256` |

Each archive contains a `helixpack-<target>/` directory with the `helixpack` binary, `libhelixpack.a`,
`helixpack.h`, `helixpack.1`, Bash, Zsh, and Fish completions, `README.md`, `LICENSE`, and
`helixpack.spdx.json` (SPDX 2.3 JSON SBOM). The workflow runs `cargo deny check` before the build.
It generates the SBOM with `cargo-sbom`, runs tests and the C ABI check, builds both targets, and
writes matching `.sha256` files. Archives, checksum files, and the SBOM are uploaded as artifacts.
No step signs or notarizes the binaries.

## C ABI

[include/helixpack.h](include/helixpack.h) declares `helixpack_open`, `helixpack_list`,
`helixpack_extract`, and `helixpack_close` for `libhelixpack.a`. `helixpack_open` validates archive
metadata. `helixpack_list` visits each record. `helixpack_extract` extracts a record by zero-based
ordinal into a caller buffer. `helixpack_close` releases the handle. See
[include/README.md](include/README.md) for status codes, buffer rules, and callback behavior. Run
`./scripts/check-c-abi.sh` to build the library and run the C smoke test.

## Dependencies

HelixPack depends on three crates at runtime:

- `blake3`: BLAKE3 footer digest of the original stream.
- `crc32c`: CRC32C for blocks and metadata.
- `clap`: CLI argument parsing.

Tests use `serde_json` to validate JSON output and `tempfile` to create isolated test directories.

## Development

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

`cargo test` covers the container, codecs, golden vectors, byte-flip and truncation cases,
determinism checks, and record extraction. The fetch scripts download the pinned E. coli FASTA
and DRR185769_1 FASTQ and verify their SHA-256. `check-bench.sh` fails when helixpack archive size
regresses by more than 5 percent against the committed baseline, and for E. coli it also fails when
the archive exceeds GenZ or zstd size. `bench.sh` regenerates `benches/baseline.json` from the pinned
datasets and the pinned GenZ commit. CI runs format, clippy with warnings denied, tests, `cargo deny
check`, the C ABI check, the roundtrip corpus, the determinism check, and `check-bench.sh` on Ubuntu.
A scheduled workflow runs each fuzz target for 300 seconds.

## Compatibility and versioning

Releases follow Semantic Versioning 2.0.0. The archive header stores major and minor format version
1.0.

Build requires Rust 1.88 or newer with Cargo. The release workflow builds Linux x86-64 and macOS
arm64. Other targets are not built by the release workflow. HelixPack is CPU only. Upgrade by
replacing the binary. HelixPack stores no configuration or state directory.

## Documentation

| Document | Contents |
|---|---|
| [`src/README.md`](src/README.md) | Source module map |
| [`tests/README.md`](tests/README.md) | Test layout and golden vectors |
| [`scripts/README.md`](scripts/README.md) | Corpus, determinism, benchmark, fuzz, and C ABI scripts |
| [`benches/README.md`](benches/README.md) | Benchmark baseline, commands, and regression policy |
| [`include/README.md`](include/README.md) | C ABI functions, status codes, and buffer rules |
| [`man/README.md`](man/README.md) | Manual page source and installation path |
| [`completions/README.md`](completions/README.md) | Bash, Zsh, and Fish completion files |
| [`fuzz/README.md`](fuzz/README.md) | Fuzz targets and local runner |

## Support and security

Report bugs in the [repository issue tracker](https://github.com/HEKPYTO/HELIXPACK/issues). Include
the HelixPack version from `helixpack --version`, operating system, and a minimal input or archive
that reproduces the problem.

Report security issues privately through
[GitHub private vulnerability reporting](https://github.com/HEKPYTO/HELIXPACK/security/advisories/new).
Do not include vulnerability details in a public issue.

## License

Apache License 2.0. See [LICENSE](LICENSE).

# HelixPack

![version](https://img.shields.io/badge/version-0.1.0-blue)
![Rust](https://img.shields.io/badge/Rust-1.88-orange)
![license](https://img.shields.io/badge/license-Apache--2.0-blue)

HelixPack is a lossless, seekable archive for FASTA and FASTQ files. It preserves every input byte,
including headers, IUPAC codes, lowercase bases, gaps, line wrapping, line endings, and quality scores.
It stores a checksum for every block and a BLAKE3 digest of the complete original stream, and it carries
a record index for random access by record name or ordinal.

## Features

- Canonical v1 container layout with little-endian integers.
- Mandatory CRC32C per block and a BLAKE3 footer digest over the original stream.
- 2-bit FASTA stream codec with an IUPAC and lowercase exception stream, a formatting stream,
  RNA alphabet selection, and raw fallback when encoding does not shrink a block.
- FASTQ stream codec with record-aligned blocks, 2-bit sequence packing, exception stream, plus and
  minus separator lines, raw and byte-RLE quality streams, and raw fallback.
- FASTA and FASTQ record indexes with name and byte range per record, exposed by `list` and
  `extract` with block seeking.
- Fuzz targets for container parsing, block decoding, record index parsing, and CLI arguments.
- Deterministic archive bytes, independent of thread count.
- Rust library and CLI with no runtime dependency on Python or JavaScript.
- Byte-exact roundtrip on FASTA, FASTQ, and arbitrary input bytes.

FASTA and FASTQ blocks use their stream codec when it is smaller and the raw codec otherwise;
generic inputs use raw blocks.

## Prerequisites and quick start

Prerequisites: a stable Rust toolchain (1.88 or newer) with Cargo.

```sh
cargo build --release
target/release/helixpack compress -o genome.hlx genome.fa
target/release/helixpack test genome.hlx
target/release/helixpack info genome.hlx
target/release/helixpack list genome.hlx
target/release/helixpack extract --record seq1 --stdout genome.hlx
target/release/helixpack decompress -o genome.fa.out genome.hlx
```

## Results

| Check | Result | Reproduce |
|---|---|---|
| Byte-exact roundtrip corpus (FASTA, FASTQ, arbitrary bytes) | pass | `./scripts/roundtrip-corpus.sh` |
| Deterministic archive bytes across thread counts | pass | `./scripts/check-determinism.sh` |
| Corruption and truncation rejection | pass | `cargo test` |
| Record extraction and block seeking | pass | `cargo test` |
| C ABI smoke test | pass | `./scripts/check-c-abi.sh` |
| Container, codec, and golden vector tests | pass | `cargo test` |

### E. coli K-12 MG1655 benchmark

Lower is better for archive bytes and times; higher is better for ratio. The best result per metric is
bold. Losses are kept in the table.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---|---|---|---|
| helixpack | **1,160,678** | **4.0563** | 107 | 187 |
| gzip -9 | 1,387,088 | 3.3942 | 7,197 | 19 |
| zstd -19 | 1,315,192 | 3.5797 | 3,846 | 7 |
| GenZ checksum | 1,160,727 | 4.0561 | **7** | **4** |

### FASTQ DRR185769_1 benchmark

Lower is better for archive bytes and times; higher is better for ratio. The best result per metric is
bold. Losses are kept in the table.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---|---|---|---|
| helixpack | 12,476,207 | 1.8308 | 382 | 598 |
| gzip -9 | 6,606,733 | 3.4573 | 13,003 | 117 |
| zstd -19 | **4,422,772** | **5.1645** | 19,541 | 32 |
| GenZ checksum | 7,276,402 | 3.1391 | **32** | **41** |

The whole-stream quality candidate comparison on this FASTQ is 10,878,136 bytes for raw quality and
6,886,639 bytes for a byte-RLE quality estimate (the codec resets runs at 8 MiB block boundaries).
helixpack selects byte-RLE and still loses to GenZ and zstd mainly because quality encoding and record
index overhead are larger.

Inputs: NC_000913.3, 4,708,035 bytes, SHA-256
`6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7`; DRR185769_1, 22,841,338 bytes,
SHA-256 `b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68`. Host: 13th Gen Intel(R)
Core(TM) i9-13900K, 33,386,418,176 bytes RAM, 4 threads. Values are the minimum of 5 runs. Exact
commands and machine-readable values are in [benches/baseline.json](benches/baseline.json); regenerate
with `./scripts/bench.sh`.

## C ABI

[include/helixpack.h](include/helixpack.h) declares `helixpack_open`, `helixpack_list`,
`helixpack_extract`, and `helixpack_close` for the static library. Run `./scripts/check-c-abi.sh` to
build and smoke test the C interface against the golden archive.

## Dependencies

- `blake3`: footer digest of the original stream.
- `crc32c`: hardware-accelerated CRC32C for blocks and metadata.
- `clap`: CLI argument parsing.
- `serde_json` (dev): JSON output validation in CLI tests.
- `tempfile` (dev): isolated test directories.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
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

## Packaging

Release v0.1.0 includes Linux x86-64 and macOS arm64 archives with the binary, static library,
C header, manual page, shell completions, `README.md`, `LICENSE`, and SPDX SBOM. Each archive has a
matching `.sha256` checksum file.

## Documentation

| Document | Contents |
|---|---|
| [`src/README.md`](src/README.md) | Source module map |
| [`tests/README.md`](tests/README.md) | Test layout and golden vectors |
| [`scripts/README.md`](scripts/README.md) | Corpus, determinism, benchmark, fuzz, and C ABI scripts |
| [`benches/README.md`](benches/README.md) | Committed FASTA and FASTQ benchmark baseline and commands |
| [`include/README.md`](include/README.md) | C ABI functions and status codes |
| [`man/README.md`](man/README.md) | Manual page source and installation path |
| [`completions/README.md`](completions/README.md) | Bash, Zsh, and Fish completion files |
| [`fuzz/README.md`](fuzz/README.md) | Fuzz targets and local runner |

## Support and compatibility

- Build requires Rust 1.88 or newer with Cargo.
- Release workflows build and test Linux x86-64 and macOS arm64 targets. Other targets are not built by the release workflow.
- No Python or JavaScript runtime is required.

## Versioning and upgrading

HelixPack releases follow Semantic Versioning 2.0.0. The archive header carries its own major and minor format version; format v1 is version 1.0.

Upgrade by replacing the binary. HelixPack stores no configuration or state directory.

## Reporting bugs and privacy

Report bugs in the repository issue tracker. Include the HelixPack version, operating system, and a minimal input or archive that reproduces the problem.

### Telemetry

HelixPack collects no telemetry, no analytics, and no crash reports. The CLI makes no network calls.

## License

Licensed under the Apache License 2.0. See [LICENSE](LICENSE).

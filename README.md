# HelixPack

![version](https://img.shields.io/badge/version-0.1.0-blue)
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
- FASTA record index with name and byte range per record.
- Deterministic archive bytes, independent of thread count.
- Rust library and CLI with no runtime dependency on Python or JavaScript.
- Byte-exact roundtrip on FASTA, FASTQ, and arbitrary input bytes.

FASTA blocks use the stream codec when it is smaller and the raw codec otherwise; generic and FASTQ
inputs currently use raw blocks.

## Prerequisites and quick start

Prerequisites: a stable Rust toolchain (1.88 or newer) with Cargo.

```sh
cargo build --release
target/release/helixpack compress -o genome.hlx genome.fa
target/release/helixpack test genome.hlx
target/release/helixpack info genome.hlx
target/release/helixpack decompress -o genome.fa.out genome.hlx
```

## Results

| Check | Result | Reproduce |
|---|---|---|
| Byte-exact roundtrip corpus | pass | `./scripts/roundtrip-corpus.sh` |
| Deterministic archive bytes across thread counts | pass | `./scripts/check-determinism.sh` |
| Corruption and truncation rejection | pass | `cargo test` |
| Container, codec, and golden vector tests | pass | `cargo test` |

### E. coli K-12 MG1655 benchmark

Lower is better for archive bytes and times; higher is better for ratio. The best result per metric is
bold. Losses are kept in the table.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---|---|---|---|
| helixpack | **1,160,678** | **4.0563** | 93 | 127 |
| gzip -9 | 1,387,088 | 3.3942 | 7,187 | 25 |
| zstd -19 | 1,315,192 | 3.5797 | 3,705 | 7 |
| GenZ checksum | 1,160,727 | 4.0561 | **8** | **4** |

Input: NC_000913.3, 4,708,035 bytes, SHA-256
`6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7`. Host: 13th Gen Intel(R)
Core(TM) i9-13900K, 33,386,418,176 bytes RAM, 4 threads. Values are the minimum of 5 runs. Exact
commands and machine-readable values are in [benches/baseline.json](benches/baseline.json); regenerate
with `./scripts/bench.sh`.

## Dependencies

- `blake3`: footer digest of the original stream.
- `crc32c`: hardware-accelerated CRC32C for blocks and metadata.
- `clap`: CLI argument parsing.
- `tempfile` (dev): isolated test directories.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
 cargo test
 cargo deny check
 ./scripts/fetch-ecoli.sh
 ./scripts/roundtrip-corpus.sh
 ./scripts/check-determinism.sh
 ./scripts/check-bench.sh
 ./scripts/bench.sh
```

## Documentation

- [src/README.md](src/README.md): source module map.
- [tests/README.md](tests/README.md): test layout and golden vectors.
- [scripts/README.md](scripts/README.md): corpus, determinism, benchmark, and data fetch scripts.
- [benches/README.md](benches/README.md): committed E. coli benchmark baseline and commands.

## License

Licensed under the Apache License 2.0. See [LICENSE](LICENSE).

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
- FASTA record index with name and byte range per record.
- Deterministic archive bytes, independent of thread count.
- Rust library and CLI with no runtime dependency on Python or JavaScript.
- Byte-exact roundtrip on FASTA, FASTQ, and arbitrary input bytes.

Archives currently store blocks with the raw codec.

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
| Container unit and golden vector tests | pass | `cargo test` |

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
```

## Documentation

- [src/README.md](src/README.md): source module map.
- [tests/README.md](tests/README.md): test layout and golden vectors.
- [scripts/README.md](scripts/README.md): corpus, determinism, and data fetch scripts.

## License

Licensed under the Apache License 2.0. See [LICENSE](LICENSE).

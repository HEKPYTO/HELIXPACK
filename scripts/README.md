# scripts

All scripts are bash with `set -euo pipefail` and use the debug binary at `target/debug/helixpack`
unless `HELIXPACK_BIN` is set.

- `fetch-ecoli.sh`: downloads the pinned NC_000913.3 FASTA into `target/test-data/NC_000913.3.fa`,
  verifies its SHA-256, and skips the download when the verified file already exists.
- `roundtrip-corpus.sh`: compresses, verifies, decompresses, and byte-compares a synthetic FASTA file,
  a synthetic FASTQ file, a 256-byte binary file, and the pinned E. coli file when present. It also
  checks thread-count determinism, a byte-flip corruption case, a truncation case, and that no partial
  output remains after a failed decompress.
- `check-determinism.sh`: builds a FASTA input larger than the 8 MiB block target, compresses it with
  1, 4, and 8 threads, compares the archive bytes, then verifies and roundtrips the result.

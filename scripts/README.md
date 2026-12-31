# scripts

All scripts are bash with `set -euo pipefail` and use the debug binary at `target/debug/helixpack`
unless `HELIXPACK_BIN` is set.

- `fetch-ecoli.sh`: downloads the pinned NC_000913.3 FASTA into `target/test-data/NC_000913.3.fa`,
  verifies its SHA-256, skips the download when the verified file already exists, and retries
  transient IPv4 network failures.
- `fetch-fastq.sh`: downloads the pinned DRR185769_1 FASTQ into
  `target/test-data/DRR185769_1.fastq`, verifies its SHA-256, skips the download when the verified
  file already exists, and retries transient IPv4 network failures.
- `roundtrip-corpus.sh`: compresses, verifies, decompresses, and byte-compares a synthetic FASTA file,
  a synthetic FASTQ file, a 256-byte binary file, and the pinned E. coli file when present. It also
  checks thread-count determinism, a byte-flip corruption case, a truncation case, and that no partial
  output remains after a failed decompress.
- `check-determinism.sh`: builds a FASTA input larger than the 8 MiB block target, compresses it with
  1, 4, and 8 threads, compares the archive bytes, then verifies and roundtrips the result.
- `bench.sh`: builds the release binary and the GenZ reference binary, times minimum-of-five
  compress and decompress runs for helixpack, gzip -9, zstd -19, and GenZ checksum on the pinned
  E. coli FASTA and DRR185769_1 FASTQ, verifies every output byte-exactly, writes
  `benches/baseline.json`, and prints comparison tables.
- `check-bench.sh`: runs the release binary on both datasets and fails when helixpack archive size
  regresses by more than 5 percent against the baseline; for E. coli it also fails when the archive
  is larger than GenZ or zstd size. It prints the timing ratio against the committed baseline on the
  matching CPU. Set `BENCH_STRICT_TIME=1` to fail when compress or decompress time regresses by more
  than 5 percent on that CPU.
- `check-fuzz.sh`: seeds local fuzz corpora from the golden vectors and runs the container parser,
  block decoder, record index, and CLI argument fuzz targets for `FUZZ_SECONDS` per target (default
  10).
- `check-c-abi.sh`: builds the release static library, compiles the C smoke test against
  `include/helixpack.h`, and runs open, list, extract, and close against the golden FASTA archive.

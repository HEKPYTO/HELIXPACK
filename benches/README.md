# benches

[baseline.json](baseline.json) is the committed benchmark baseline for two pinned public datasets:

- E. coli K-12 MG1655 FASTA (NC_000913.3, SHA-256
  `6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7`)
- SRA FASTQ DRR185769_1 (SHA-256
  `b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68`)

It records CPU model, RAM, thread count, number of timed runs, input bytes and SHA-256, exact
commands for each tool, and archive bytes, ratio, compress milliseconds, and decompress milliseconds
for helixpack, gzip -9, zstd -19, and GenZ with mandatory checksums. For the FASTQ dataset it also
records the concatenated raw quality bytes and a whole-stream byte-RLE quality estimate; the codec
resets runs at 8 MiB block boundaries.

Times are the minimum of five runs. `scripts/bench.sh` regenerates this file and prints the
comparison tables. `scripts/check-bench.sh` fails when helixpack archive size regresses by more than
5 percent against the committed baseline for either dataset, and for the E. coli dataset also fails
when the archive exceeds GenZ or zstd size. The FASTQ dataset records losses against GenZ and zstd
without failing the check. Wall-clock timing varies on shared hosts, so timing regression of more
than 5 percent is enforced on the baseline CPU when `BENCH_STRICT_TIME=1`; the measured ratio
against baseline timing is always printed.

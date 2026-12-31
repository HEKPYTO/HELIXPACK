# benches

[baseline.json](baseline.json) is the committed benchmark baseline for the pinned E. coli K-12 MG1655
FASTA (NC_000913.3, SHA-256
`6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7`).

It records CPU model, RAM, thread count, number of timed runs, input bytes and SHA-256, exact
commands for each tool, and archive bytes, ratio, compress milliseconds, and decompress
milliseconds for helixpack, gzip -9, zstd -19, and GenZ with mandatory checksums.

Times are the minimum of five runs. `scripts/bench.sh` regenerates this file and prints the
comparison table. `scripts/check-bench.sh` fails when the archive exceeds the baseline, GenZ, or zstd
size, or regresses by more than 5 percent. Wall-clock timing varies on shared hosts, so timing
regression of more than 5 percent is enforced on the baseline CPU when `BENCH_STRICT_TIME=1`; the
measured ratio against baseline timing is always printed.
